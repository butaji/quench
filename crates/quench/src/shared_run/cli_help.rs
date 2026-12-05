//! The development CLI's help text and its bash completion script.

use std::fmt::Write as _;

/// The column where the description of a help option starts.
const OPTION_DESCRIPTION_COLUMN: usize = 34;

/// The options a build with OpenSSL's provider lists in addition.
const OPENSSL_HELP_OPTIONS: [(&str, &str); 8] = [
    ("--openssl-config=...", "load an OpenSSL configuration file"),
    ("--tls-cipher-list=...", "specify TLS cipher suites"),
    ("--use-bundled-ca", "use bundled root certificates"),
    ("--use-openssl-ca", "use OpenSSL's default CA store"),
    ("--use-system-ca", "use system root certificates"),
    ("--enable-fips", "enable FIPS mode"),
    (
        "--enable-fips-indicator-events",
        "enable FIPS indicator events",
    ),
    ("--force-fips", "force FIPS mode"),
];

pub(super) fn print_bash_completion() {
    // Match Node's completion protocol while advertising the options this
    // executable accepts through its CLI parser.
    print!(
        r#"_node_complete() {{
  local cur_word options
  cur_word="${{COMP_WORDS[COMP_CWORD]}}"
  if [[ "${{cur_word}}" == -* ]] ; then
    COMPREPLY=( $(compgen -W '--help --version --eval --print --check --input-type --experimental-vfs --tls-cipher-list --use-openssl-ca --use-system-ca --use-bundled-ca --test --test-only --test-reporter --bench --bench-reporter --bench-samples --expose-internals' -- "${{cur_word}}") )
    return 0
  else
    COMPREPLY=( $(compgen -f "${{cur_word}}") )
    return 0
  fi
}}
complete -o filenames -o nospace -o bashdefault -F _node_complete node node_g
"#
    );
}

/// Print the supported command-line surface with Node's color conventions.
/// Keep styling limited to tokens so stripping ANSI escapes preserves columns.
pub(super) fn print_cli_help() {
    let paint = HelpPaint {
        color: help_color(),
    };
    let mut output = String::new();
    writeln!(output, "Usage: quench [options] [ script.js ] [arguments]").unwrap();
    writeln!(output).unwrap();
    writeln!(output, "{}", paint.header("Options:")).unwrap();
    write_option_rows(&mut output, &paint, &help_options());
    writeln!(output).unwrap();
    writeln!(output, "{}", paint.header("Environment variables:")).unwrap();
    write_environment_rows(&mut output, &paint);
    writeln!(output).unwrap();
    writeln!(
        output,
        "For more information, see {}",
        paint.url("https://nodejs.org/en/docs/")
    )
    .unwrap();
    // A closed pipe (for example, `quench --help | head`) is a normal
    // consumer behavior and should not panic or turn help into an error.
    let _ = std::io::Write::write_all(&mut std::io::stdout().lock(), output.as_bytes());
}

/// Whether help output is painted: `FORCE_COLOR` decides when it is set, else a color terminal
/// without `NO_COLOR` or `NODE_DISABLE_COLORS`.
fn help_color() -> bool {
    use std::io::IsTerminal as _;

    match std::env::var_os("FORCE_COLOR") {
        // Node treats FORCE_COLOR as an explicit override for NO_COLOR and
        // NODE_DISABLE_COLORS, except for the documented value `0`.
        Some(value) => value != "0",
        None => {
            std::io::stdout().is_terminal()
                && std::env::var_os("NO_COLOR").is_none()
                && std::env::var_os("NODE_DISABLE_COLORS").is_none()
        }
    }
}

/// The help's tokens, each wrapped in its style only when color is on.
struct HelpPaint {
    color: bool,
}

impl HelpPaint {
    fn paint(&self, text: &str, code: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    fn header(&self, text: &str) -> String {
        self.paint(text, "1")
    }

    fn option(&self, text: &str) -> String {
        self.paint(text, "32")
    }

    fn env_var(&self, text: &str) -> String {
        self.paint(text, "35")
    }

    fn url(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[34m\x1b[4m{text}\x1b[24m\x1b[39m")
        } else {
            text.to_owned()
        }
    }
}

/// The options the help lists, each with its description; the TLS and ICU ones follow the
/// build's features.
fn help_options() -> Vec<(&'static str, &'static str)> {
    let mut options = vec![
        ("-e, --eval=...", "evaluate script"),
        ("-p, --print", "evaluate script and print result"),
        ("-c, --check", "syntax check script without executing"),
        ("-h, --help", "print this help message"),
        ("-v, --version", "print Node.js version"),
        ("--input-type=...", "set the input type for string input"),
        (
            "--max-http-header-size=...",
            "set the maximum HTTP header size",
        ),
        (
            "--experimental-vfs",
            "enable the experimental virtual filesystem",
        ),
    ];
    if cfg!(quench_openssl_provider) {
        options.extend(OPENSSL_HELP_OPTIONS);
    }
    if cfg!(quench_icu) {
        options.push(("--icu-data-dir=...", "set ICU data load path"));
    }
    options
}

/// Writes each option with its description aligned on the option column.
fn write_option_rows(output: &mut String, paint: &HelpPaint, options: &[(&str, &str)]) {
    for (name, description) in options {
        // Measure the unstyled token: ANSI escapes are zero-width, but Rust's
        // formatter counts their bytes when applying a field width.
        let padding = OPTION_DESCRIPTION_COLUMN.saturating_sub(name.len());
        writeln!(
            output,
            "  {}{}{}",
            paint.option(name),
            " ".repeat(padding),
            description
        )
        .unwrap();
    }
}

/// Writes the environment variables the CLI reads, with their descriptions.
fn write_environment_rows(output: &mut String, paint: &HelpPaint) {
    for (name, description) in [
        ("FORCE_COLOR", "enable colored output"),
        ("NO_COLOR", "disable colored output"),
        ("NODE_NO_WARNINGS", "set to 1 to silence process warnings"),
        ("NODE_OPTIONS", "set CLI options in the environment"),
    ] {
        writeln!(output, "  {}  {description}", paint.env_var(name)).unwrap();
    }
    if cfg!(quench_icu) {
        writeln!(
            output,
            "  {}  Set the ICU data load path",
            paint.env_var("NODE_ICU_DATA")
        )
        .unwrap();
    }
}
