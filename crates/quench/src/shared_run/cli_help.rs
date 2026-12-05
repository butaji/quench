//! The development CLI's help text and its bash completion script.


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
    use std::fmt::Write as _;
    use std::io::IsTerminal as _;

    let force_color = std::env::var_os("FORCE_COLOR");
    let color = match force_color {
        // Node treats FORCE_COLOR as an explicit override for NO_COLOR and
        // NODE_DISABLE_COLORS, except for the documented value `0`.
        Some(value) => value != "0",
        None => {
            std::io::stdout().is_terminal()
                && std::env::var_os("NO_COLOR").is_none()
                && std::env::var_os("NODE_DISABLE_COLORS").is_none()
        }
    };
    let paint = |text: &str, code: &str| {
        if color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    };
    let header = |text: &str| paint(text, "1");
    let option = |text: &str| paint(text, "32");
    let env_var = |text: &str| paint(text, "35");
    let url = |text: &str| {
        if color {
            format!("\x1b[34m\x1b[4m{text}\x1b[24m\x1b[39m")
        } else {
            text.to_owned()
        }
    };

    let mut output = String::new();
    writeln!(output, "Usage: quench [options] [ script.js ] [arguments]").unwrap();
    writeln!(output).unwrap();
    writeln!(output, "{}", header("Options:")).unwrap();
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
        options.extend([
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
        ]);
    }
    if cfg!(quench_icu) {
        options.push(("--icu-data-dir=...", "set ICU data load path"));
    }
    // Quench does not currently build the Node inspector.
    for (name, description) in options {
        // Measure the unstyled token: ANSI escapes are zero-width, but Rust's
        // formatter counts their bytes when applying a field width.
        let padding = 34usize.saturating_sub(name.len());
        writeln!(
            output,
            "  {}{}{}",
            option(name),
            " ".repeat(padding),
            description
        )
        .unwrap();
    }
    writeln!(output).unwrap();
    writeln!(output, "{}", header("Environment variables:")).unwrap();
    for (name, description) in [
        ("FORCE_COLOR", "enable colored output"),
        ("NO_COLOR", "disable colored output"),
        ("NODE_NO_WARNINGS", "set to 1 to silence process warnings"),
        ("NODE_OPTIONS", "set CLI options in the environment"),
    ] {
        writeln!(output, "  {}  {description}", env_var(name)).unwrap();
    }
    if cfg!(quench_icu) {
        writeln!(
            output,
            "  {}  Set the ICU data load path",
            env_var("NODE_ICU_DATA")
        )
        .unwrap();
    }
    writeln!(output).unwrap();
    writeln!(
        output,
        "For more information, see {}",
        url("https://nodejs.org/en/docs/")
    )
    .unwrap();
    // A closed pipe (for example, `quench --help | head`) is a normal
    // consumer behavior and should not panic or turn help into an error.
    let _ = std::io::Write::write_all(&mut std::io::stdout().lock(), output.as_bytes());
}
