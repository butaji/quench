//! `getColorDepth(env)` and `shouldColorize(stream)` (internal/tty.js, internal/util/colors.js)
//! on a Unix platform, over any environment. It uses `core` alone: the runtime's `tty` module
//! reads a JavaScript object through it, and a strict image (`aot::strict`) links the same
//! source to answer, as it starts, the color question its build-time run asked.

/// The color depths `getColorDepth` reports: bits per color.
pub(crate) const COLORS_2: f64 = 1.0;
pub(crate) const COLORS_16: f64 = 4.0;
pub(crate) const COLORS_256: f64 = 8.0;
pub(crate) const COLORS_16M: f64 = 24.0;

/// `TERM` values with a known depth.
const TERM_DEPTHS: &[(&str, f64)] = &[
    ("eterm", COLORS_16),
    ("cons25", COLORS_16),
    ("console", COLORS_16),
    ("cygwin", COLORS_16),
    ("dtterm", COLORS_16),
    ("gnome", COLORS_16),
    ("hurd", COLORS_16),
    ("jfbterm", COLORS_16),
    ("konsole", COLORS_16),
    ("kterm", COLORS_16),
    ("mlterm", COLORS_16),
    ("mosh", COLORS_16M),
    ("putty", COLORS_16),
    ("st", COLORS_16),
    ("rxvt-unicode-24bit", COLORS_16M),
    ("terminator", COLORS_16M),
    ("xterm-kitty", COLORS_16M),
];

/// The CI services whose variable names a depth.
const CI_DEPTHS: &[(&str, f64)] = &[
    ("APPVEYOR", COLORS_256),
    ("BUILDKITE", COLORS_256),
    ("CIRCLECI", COLORS_16M),
    ("DRONE", COLORS_256),
    ("GITEA_ACTIONS", COLORS_16M),
    ("GITHUB_ACTIONS", COLORS_16M),
    ("GITLAB_CI", COLORS_256),
    ("TRAVIS", COLORS_256),
];

/// How a `TERM` pattern matches a lowercased `TERM`.
enum Pattern {
    Contains(&'static str),
    Prefix(&'static str),
    /// `/^con[0-9]*x[0-9]/`.
    ConsoleSize,
}

/// The `TERM` patterns of 16-color terminals (`TERM_ENVS_REG_EXP`).
const SIXTEEN_COLOR_TERMS: &[Pattern] = &[
    Pattern::Contains("ansi"),
    Pattern::Contains("color"),
    Pattern::Contains("linux"),
    Pattern::Contains("direct"),
    Pattern::ConsoleSize,
    Pattern::Prefix("rxvt"),
    Pattern::Prefix("screen"),
    Pattern::Prefix("xterm"),
    Pattern::Prefix("vt100"),
    Pattern::Prefix("vt220"),
];

/// Whether `text`, lowercased, starts with `prefix` (lowercase ASCII). Every pattern and
/// name here is ASCII; the one non-ASCII character JavaScript lowercases to an ASCII letter,
/// U+212A KELVIN SIGN, is the one `TERM` this reads apart from `toLowerCase`.
fn starts_lower(text: &[u8], prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

impl Pattern {
    fn matches(&self, term: &[u8]) -> bool {
        match self {
            Self::Contains(part) => (0..term.len())
                .any(|at| term.get(at..).is_some_and(|rest| starts_lower(rest, part))),
            Self::Prefix(prefix) => starts_lower(term, prefix),
            Self::ConsoleSize => {
                if !starts_lower(term, "con") {
                    return false;
                }
                let (_, rest) = after_digits(term.get("con".len()..).unwrap_or_default());
                matches!(rest, [b'x' | b'X', next, ..] if next.is_ascii_digit())
            }
        }
    }
}

/// The environment `getColorDepth` reads: each variable, or `None` when unset.
/// A value is read as its bytes: every value this compares against is ASCII, so a value that
/// is not UTF-8 reads as the runtime's lossy text of it does.
pub(crate) trait Environment {
    type Text: AsRef<[u8]>;
    fn variable(&self, name: &str) -> Option<Self::Text>;
    fn has(&self, name: &str) -> bool;
}

/// Whether `env` sets `name` to a nonempty value.
fn nonempty(env: &impl Environment, name: &str) -> bool {
    env.variable(name)
        .is_some_and(|value| !value.as_ref().is_empty())
}

/// `getColorDepth(env)` (internal/tty.js) on a Unix platform.
pub(crate) fn color_depth(env: &impl Environment) -> f64 {
    if let Some(force) = env.variable("FORCE_COLOR") {
        return forced_depth(force.as_ref());
    }
    if disables_color(env) {
        return COLORS_2;
    }
    marked_depth(env)
        .or_else(|| term_depth(env))
        .or_else(|| nonempty(env, "COLORTERM").then_some(COLORS_16))
        .unwrap_or(COLORS_2)
}

/// The depth a set `FORCE_COLOR` names.
fn forced_depth(force: &[u8]) -> f64 {
    match force {
        b"" | b"1" | b"true" => COLORS_16,
        b"2" => COLORS_256,
        b"3" => COLORS_16M,
        _ => COLORS_2,
    }
}

/// Whether `env` turns color off: `NODE_DISABLE_COLORS`, `NO_COLOR`, or `TERM=dumb`.
fn disables_color(env: &impl Environment) -> bool {
    env.variable("NODE_DISABLE_COLORS").is_some()
        || env.variable("NO_COLOR").is_some()
        || env
            .variable("TERM")
            .is_some_and(|term| term.as_ref() == b"dumb")
}

/// The depth a variable that names the host (multiplexer, agent, CI service, TeamCity,
/// terminal program or `COLORTERM`) declares, checked in `getColorDepth`'s order.
fn marked_depth(env: &impl Environment) -> Option<f64> {
    if nonempty(env, "TMUX") {
        return Some(COLORS_16M);
    }
    if env.has("TF_BUILD") && env.has("AGENT_NAME") {
        return Some(COLORS_16);
    }
    if env.has("CI") {
        return Some(ci_depth(env));
    }
    if let Some(version) = env.variable("TEAMCITY_VERSION") {
        return Some(if teamcity_supports_color(version.as_ref()) {
            COLORS_16
        } else {
            COLORS_2
        });
    }
    env.variable("TERM_PROGRAM")
        .and_then(|program| term_program_depth(env, program.as_ref()))
        .or_else(|| {
            env.variable("COLORTERM")
                .is_some_and(|value| matches!(value.as_ref(), b"truecolor" | b"24bit"))
                .then_some(COLORS_16M)
        })
}

/// The depth of a CI run: the named service's, else `codeship` alone reads as 256 colors.
fn ci_depth(env: &impl Environment) -> f64 {
    if let Some((_, depth)) = CI_DEPTHS.iter().find(|(name, _)| env.has(name)) {
        return *depth;
    }
    if env
        .variable("CI_NAME")
        .is_some_and(|name| name.as_ref() == b"codeship")
    {
        COLORS_256
    } else {
        COLORS_2
    }
}

/// The depth a `TERM_PROGRAM` names; `iTerm.app` reads its version, which may be old.
fn term_program_depth(env: &impl Environment, program: &[u8]) -> Option<f64> {
    match program {
        b"iTerm.app" => {
            let version = env.variable("TERM_PROGRAM_VERSION");
            let version: &[u8] = version.as_ref().map_or(b"", AsRef::as_ref);
            let old = version.is_empty() || matches!(version, [b'0' | b'1' | b'2', b'.', ..]);
            Some(if old { COLORS_256 } else { COLORS_16M })
        }
        b"HyperTerm" | b"MacTerm" => Some(COLORS_16M),
        b"Apple_Terminal" => Some(COLORS_256),
        _ => None,
    }
}

/// The depth a `TERM` names, by its own text or by one of the 16-color patterns; `None`
/// when `TERM` is unset, empty or names nothing known.
fn term_depth(env: &impl Environment) -> Option<f64> {
    let term = env.variable("TERM")?;
    let bytes = term.as_ref();
    if bytes.is_empty() {
        return None;
    }
    if contains(bytes, b"truecolor") {
        return Some(COLORS_16M);
    }
    if bytes.starts_with(b"xterm-256") {
        return Some(COLORS_256);
    }
    TERM_DEPTHS
        .iter()
        .find(|(name, _)| bytes.eq_ignore_ascii_case(name.as_bytes()))
        .map(|(_, depth)| *depth)
        .or_else(|| {
            SIXTEEN_COLOR_TERMS
                .iter()
                .any(|pattern| pattern.matches(bytes))
                .then_some(COLORS_16)
        })
}

/// Whether `text` holds `part` (case-sensitive).
fn contains(text: &[u8], part: &[u8]) -> bool {
    (0..text.len()).any(|at| text.get(at..).is_some_and(|rest| rest.starts_with(part)))
}

/// The bytes after the leading ASCII digits of `text`, and how many digits led.
fn after_digits(text: &[u8]) -> (usize, &[u8]) {
    let digits = text.iter().take_while(|byte| byte.is_ascii_digit()).count();
    (digits, text.get(digits..).unwrap_or_default())
}

/// The fewest leading digits of a TeamCity version that alone name a major version of 10 or
/// more (`\d{2,}`).
const TEAMCITY_MULTI_DIGIT: usize = 2;

/// `/^(9\.(0*[1-9]\d*)\.|\d{2,}\.)/`.
fn teamcity_supports_color(version: &[u8]) -> bool {
    let (digits, after) = after_digits(version);
    let Some(minor) = after.strip_prefix(b".") else {
        return false;
    };
    if digits >= TEAMCITY_MULTI_DIGIT {
        return true;
    }
    if digits != 1 || version.first() != Some(&b'9') {
        return false;
    }
    let zeros = minor.iter().take_while(|byte| **byte == b'0').count();
    let (significant, rest) = after_digits(minor.get(zeros..).unwrap_or_default());
    significant > 0 && rest.first() == Some(&b'.')
}

/// `shouldColorize(stream)` (internal/util/colors.js) for a Node stream over a descriptor
/// that is a terminal or not (`terminal`), whose `getColorDepth` is `WriteStream`'s: a set
/// `FORCE_COLOR` decides alone; otherwise a terminal with more than two colors.
pub(crate) fn should_colorize(env: &impl Environment, terminal: bool) -> bool {
    if let Some(force) = env.variable("FORCE_COLOR") {
        return matches!(force.as_ref(), b"" | b"1" | b"true" | b"2" | b"3");
    }
    terminal && color_depth(env) > COLORS_2
}
