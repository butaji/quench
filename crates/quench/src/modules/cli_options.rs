//! Parsed startup values for implemented Node feature switches.

/// Compare schema names at Rust binding time, without allocating a runtime index.
const fn option_name_order(left: &str, right: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering::{Equal, Greater, Less};
    let (left, right) = (left.as_bytes(), right.as_bytes());
    let mut index = 0;
    while index < left.len() && index < right.len() {
        if left[index] < right[index] {
            return Less;
        }
        if left[index] > right[index] {
            return Greater;
        }
        index += 1;
    }
    if left.len() < right.len() {
        Less
    } else if left.len() > right.len() {
        Greater
    } else {
        Equal
    }
}

const fn option_index<T>(schema: &[(&str, T)], name: &str) -> usize {
    let mut index = 0;
    while index < schema.len() {
        if matches!(
            option_name_order(schema[index].0, name),
            std::cmp::Ordering::Equal
        ) {
            return index;
        }
        index += 1;
    }
    panic!("option belongs to its declared schema")
}

/// Preserve the old public lexical iteration order; the declaration owns each default.
const fn option_order<T, const N: usize>(schema: &[(&str, T)]) -> [u16; N] {
    assert!(N == schema.len() && N <= u16::MAX as usize);
    let mut order = [0; N];
    let mut index = 0;
    while index < N {
        let mut slot = index;
        while slot > 0
            && matches!(
                option_name_order(schema[order[slot - 1] as usize].0, schema[index].0),
                std::cmp::Ordering::Greater
            )
        {
            order[slot] = order[slot - 1];
            slot -= 1;
        }
        if slot > 0 {
            assert!(!matches!(
                option_name_order(schema[order[slot - 1] as usize].0, schema[index].0),
                std::cmp::Ordering::Equal
            ));
        }
        order[slot] = index as u16;
        index += 1;
    }
    order
}

macro_rules! option_schema {
    ($table:ident, $lookup:ident, $order:ident, $ty:ty, [$(($name:literal, $default:expr)),* $(,)?]) => {
        const $table: &[(&str, $ty)] = &[$(($name, $default)),*];
        const $order: [u16; $table.len()] = option_order($table);
        #[inline(always)]
        fn $lookup(name: &str) -> Option<usize> {
            match name { $($name => Some(const { option_index($table, $name) }),)* _ => None }
        }
    };
}

include!("node_option_tables.rs");
option_schema!(
    BOOLEAN_OPTIONS,
    boolean_index,
    BOOLEAN_ORDER,
    bool,
    [
        // The default Node condition includes native addon exports. Workers can
        // opt out with --no-addons, which is also a valid boolean negation.
        ("--addons", true),
        // Node exposes the async context-frame switch even when the runtime's
        // AsyncLocalStorage implementation does not depend on V8 context frames.
        ("--async-context-frame", true),
        // These switches are consumed by the unchanged SDK harness even when
        // tests are run directly rather than through the file-runner CLI.
        ("--test-only", false),
        ("--test", false),
        ("--test-force-exit", false),
        ("--test-randomize", false),
        ("--test-update-snapshots", false),
        // The bundled Node 26 test runner gates MockTracker.module() on this
        // experimental startup flag; preserving it also lets child processes
        // inherit the option through process.execArgv.
        ("--experimental-test-module-mocks", false),
        // Node exposes the browser-compatible Worker global when this option is
        // active; bootstrap and WPT child workers need the parsed flag, not only
        // the original spelling in process.execArgv.
        ("--experimental-web-worker", false),
        ("--experimental-vfs", false),
        // Quench's opt-in hot module replacement (`crate::host::hmr`).
        ("--hmr", false),
        // Node's pre-execution setup always reads this option and passes its
        // value to source-map support, even when source maps are disabled.
        ("--enable-source-maps", false),
        // The VFS allow-list is part of the permission model and is only valid
        // when permission handling is explicitly enabled.
        ("--allow-fs-vfs", false),
        ("--experimental-bench", false),
        ("--experimental-stream-iter", false),
        // Node enables automatic IPv4/IPv6 connection racing by default and
        // accepts the negated flag to restore serial address attempts.
        ("--network-family-autoselection", true),
        // The Node 26 V8 build accepts this boolean flag, but the embedded V8
        // build may not expose it. Keep it in the CLI compatibility surface so
        // Node test fixtures can pass it through; it has no effect when absent
        // from the engine.
        ("--concurrent-array-buffer-sweeping", true),
        // Node 26 enables syntax detection for eval input by default; accepting
        // this switch is also required for workers inheriting its negated form.
        ("--experimental-detect-module", true),
        // Node 26 exposes WebSocket and CloseEvent unless this is negated.
        ("--experimental-websocket", true),
        // Node accepts both forms of this V8 switch on startup. The embedded V8
        // build does not expose it, but parsing the negative spelling must still
        // succeed for Node's CLI compatibility surface.
        ("--extra-info-on-fatal-exception", false),
        ("--expose-internals", false),
        ("--warnings", true),
        ("--deprecation", true),
        ("--pending-deprecation", false),
        // Permission switches are read during process warning setup and must be
        // available through CliOptions as well as preserved in execArgv.
        ("--permission", false),
        ("--permission-audit", false),
        ("--allow-addons", false),
        ("--allow-child-process", false),
        ("--allow-inspector", false),
        ("--allow-wasi", false),
        ("--allow-worker", false),
        ("--allow-openssl-store", false),
        ("--allow-ffi", false),
        // Trace startup switches are queried by Node's trace and environment
        // bootstrap code as well as retained in process.execArgv.
        ("--trace-events-enabled", false),
        ("--trace-env", false),
        ("--trace-env-js-stack", false),
        ("--trace-env-native-stack", false),
        ("--trace-warnings", false),
        ("--trace-deprecation", false),
        ("--throw-deprecation", false),
        ("--report-compact", false),
        ("--report-exclude-env", false),
        ("--report-exclude-network", false),
        ("--report-on-fatalerror", false),
        ("--report-on-signal", false),
        ("--report-uncaught-exception", false),
        // Node 26 registers these TLS protocol selectors and CA-store selectors
        // as booleans, including their automatically supported --no-* forms.
        ("--tls-min-v1.0", false),
        ("--tls-min-v1.1", false),
        ("--tls-min-v1.2", false),
        ("--tls-min-v1.3", false),
        ("--tls-max-v1.2", false),
        ("--tls-max-v1.3", false),
        ("--use-openssl-ca", false),
        ("--use-system-ca", false),
        ("--use-bundled-ca", false),
    ]
);
option_schema!(
    STRING_OPTIONS,
    string_index,
    STRING_ORDER,
    &str,
    [
        // Node 26 bootstrap reads this unconditionally; an empty value disables it.
        ("--vfs-load", ""),
        ("--input-type", "commonjs"),
        ("--tls-cipher-list", ""),
        // This is a Node startup mode, not a bare boolean: the selected behavior
        // changes the legacy Object.prototype.__proto__ accessor.
        ("--disable-proto", ""),
        ("--dns-result-order", "verbatim"),
        ("--title", ""),
        ("--report-dir", ""),
        ("--report-filename", ""),
        ("--report-signal", "SIGUSR2"),
        ("--redirect-warnings", ""),
        ("--diagnostic-dir", ""),
        // These are consumed by the CLI test runner. Keeping their values in the
        // startup parser prevents a separated value from being mistaken for the
        // test entry path.
        ("--test-isolation", "process"),
        ("--test-reporter", "spec"),
        ("--test-reporter-destination", ""),
        ("--test-shard", ""),
        ("--test-name-pattern", ""),
        ("--test-skip-pattern", ""),
        ("--test-global-setup", ""),
        ("--test-rerun-failures", ""),
        ("--test-coverage-include", ""),
        ("--test-coverage-exclude", ""),
        ("--experimental-test-tag-filter", ""),
        ("--bench-isolation", "process"),
        ("--bench-name-pattern", ""),
        ("--bench-reporter", "spec"),
        ("--bench-reporter-destination", ""),
        ("--bench-samples", ""),
        ("--bench-warmup", ""),
    ]
);
option_schema!(
    NUMBER_OPTIONS,
    number_index,
    NUMBER_ORDER,
    &str,
    [
        ("--test-timeout", "0"),
        ("--test-concurrency", "0"),
        ("--test-random-seed", "0"),
        ("--test-coverage-branches", "0"),
        ("--test-coverage-lines", "0"),
        ("--test-coverage-functions", "0"),
    ]
);
const VALUE_OPTIONS: &[&str] = &["--max-http-header-size"];

/// Return the original spelling of the first option Node forbids in
/// `NODE_OPTIONS`. These are command-line modes, not startup settings.
pub(crate) fn disallowed_node_option(environment: &str) -> Option<String> {
    const DISALLOWED: &[&str] = &[
        "--version",
        "-v",
        "--help",
        "-h",
        "--eval",
        "-e",
        "--print",
        "-p",
        "-pe",
        "-ep",
        "--check",
        "-c",
        "--interactive",
        "-i",
        "--v8-options",
        "--",
        "--test",
    ];
    parse_node_options(environment)
        .ok()?
        .into_iter()
        .find(|argument| {
            let flag = argument
                .split_once('=')
                .map_or(argument.as_str(), |(flag, _)| flag)
                .replace('_', "-");
            DISALLOWED.contains(&flag.as_str())
        })
}

/// Node's `OptionType` (src/node_options.h) for the kinds of option this parser knows.
#[derive(Clone, Copy)]
pub(crate) enum OptionType {
    Boolean = 2,
    UInteger = 4,
    String = 5,
    StringList = 7,
}

/// Every parsed option with its Node type and whether it defaults to true; a repeated
/// option is a string list whatever its single-value entry says.
pub(crate) fn option_types() -> impl Iterator<Item = (&'static str, OptionType, bool)> {
    let list = |name: &&str| repeated_index(name).is_some();
    BOOLEAN_OPTIONS
        .iter()
        .map(|&(name, default)| (name, OptionType::Boolean, default))
        .chain(
            STRING_OPTIONS
                .iter()
                .filter(move |(name, _)| !list(name))
                .map(|&(name, _)| (name, OptionType::String, false)),
        )
        .chain(
            NUMBER_OPTIONS
                .iter()
                .map(|&(name, _)| (name, OptionType::UInteger, false)),
        )
        .chain(
            EMPTY_STRING_LIST_OPTIONS
                .iter()
                .map(|&(name, ())| (name, OptionType::StringList, false)),
        )
}

/// Node's option aliases this parser accepts, each with the option it stands for.
pub(crate) const OPTION_ALIASES: &[(&str, &str)] =
    &[("-r", "--require"), ("--report-directory", "--report-dir")];

fn canonical_option(option: &str) -> &str {
    OPTION_ALIASES
        .iter()
        .find(|(alias, _)| *alias == option)
        .map_or(option, |(_, name)| name)
}
pub(crate) fn takes_string_value(option: &str) -> bool {
    STRING_OPTIONS
        .iter()
        .any(|(name, _)| *name == canonical_option(option))
        || NUMBER_OPTIONS
            .iter()
            .any(|(name, _)| *name == canonical_option(option))
        || repeated_index(canonical_option(option)).is_some()
}

const OPTION_WORD_BITS: usize = u64::BITS as usize;
const BOOLEAN_WORDS: usize = BOOLEAN_OPTIONS.len().div_ceil(OPTION_WORD_BITS);
const PROVIDED_WORDS: usize = NUMBER_OPTIONS.len().div_ceil(OPTION_WORD_BITS);
const DEFAULT_BOOLEANS: [u64; BOOLEAN_WORDS] = {
    let mut words = [0; BOOLEAN_WORDS];
    let mut index = 0;
    while index < BOOLEAN_OPTIONS.len() {
        if BOOLEAN_OPTIONS[index].1 {
            words[index / OPTION_WORD_BITS] |= 1 << (index % OPTION_WORD_BITS);
        }
        index += 1;
    }
    words
};

fn option_bit(words: &[u64], index: usize) -> bool {
    words[index / OPTION_WORD_BITS] & (1 << (index % OPTION_WORD_BITS)) != 0
}

fn set_option_bit(words: &mut [u64], index: usize, value: bool) {
    let bit = 1 << (index % OPTION_WORD_BITS);
    let word = &mut words[index / OPTION_WORD_BITS];
    if value {
        *word |= bit;
    } else {
        *word &= !bit;
    }
}

#[derive(Clone, Debug)]
pub(crate) struct CliOptions {
    /// V8 startup state; unlike Node booleans this is absent from internal/options.
    pub(crate) expose_gc: bool,
    booleans: [u64; BOOLEAN_WORDS],
    /// Only explicit text values are owned; unchanged defaults stay in the schema.
    strings: [Option<String>; STRING_OPTIONS.len()],
    numbers: [Option<String>; NUMBER_OPTIONS.len()],
    provided: [u64; PROVIDED_WORDS],
    repeated: [Vec<String>; EMPTY_STRING_LIST_OPTIONS.len()],
    /// Accepted Node booleans outside the implemented schema, in public lexical order.
    extra_booleans: Vec<(&'static str, bool)>,
}
impl Default for CliOptions {
    fn default() -> Self {
        Self {
            expose_gc: false,
            booleans: DEFAULT_BOOLEANS,
            strings: [const { None }; STRING_OPTIONS.len()],
            numbers: [const { None }; NUMBER_OPTIONS.len()],
            provided: [0; PROVIDED_WORDS],
            repeated: [const { Vec::new() }; EMPTY_STRING_LIST_OPTIONS.len()],
            extra_booleans: Vec::new(),
        }
    }
}
impl CliOptions {
    pub(crate) fn parse(
        environment: Option<&str>,
        invocation: &[String],
        pending_deprecation: bool,
    ) -> Result<Self, String> {
        let mut options = Self::default();
        options.set_boolean("--pending-deprecation", pending_deprecation);
        if let Some(environment) = environment {
            options.apply(&parse_node_options(environment).map_err(str::to_owned)?)?;
        }
        options.apply(invocation)?;
        if options.enabled("--trace-env-js-stack") || options.enabled("--trace-env-native-stack") {
            options.set_boolean("--trace-env", true);
        }
        if options.enabled("--tls-min-v1.3") && options.enabled("--tls-max-v1.2") {
            return Err("either --tls-min-v1.3 or --tls-max-v1.2 can be used, not both".to_owned());
        }
        Ok(options)
    }
}

#[path = "cli_options/access.rs"]
mod access;
#[path = "cli_options/arguments.rs"]
mod arguments;

pub(crate) use arguments::parse_node_options;

#[cfg(test)]
#[path = "cli_options/node_flag_list_tests.rs"]
mod node_flag_list_tests;
