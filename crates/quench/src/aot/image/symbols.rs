//! The symbols a dump keeps or leaves out (`finish_dumps`): the Rust paths of statics and
//! thread-locals, read from their mangled names.

/// The statics and thread-locals a dump of a saved run never carries (`image_dump::finish`):
/// the process's own (the standard library's, the allocator's, its signal, memory-policy and
/// page-release state, its clocks and trace switches, which the environment sets) and
/// libraries' thread pools and caches of the build machine's time zone. Each is a crate root
/// and module names under it, as v0 symbols spell them.
const UNDUMPED: &[&[&str]] = &[
    &["std"],
    &["core"],
    &["alloc"],
    &["quench_alloc"],
    &["quench", "shared_run"],
    &["quench", "allocator_policy"],
    &["quench", "host", "resident_pages"],
    &["quench", "host", "process_start"],
    &["quench", "modules", "process_signals_state"],
    &["quench_runtime", "trace"],
    &["quench_runtime", "clock"],
    &["quench_runtime", "vm", "date", "local_zone"],
    &["tracing_core"],
    &["parking_lot_core"],
    &["crossbeam_epoch"],
    &["rayon_core"],
    &["chrono"],
];

/// The prefix of a legacy-mangled Rust symbol, and of a v0 one.
const LEGACY_PREFIX: &str = "_ZN";
const RUST_V0_PREFIX: &str = "_R";
/// The bytes of a v0 nested path's tag: its `N` and its namespace.
const NAMESPACE_TAG_BYTES: usize = 2;

/// The crate root and the identifiers after it of a Rust symbol (v0 or legacy mangling).
fn rust_path(symbol: &str) -> Option<(String, String)> {
    let bytes = symbol.as_bytes();
    if let Some(rest) = symbol.strip_prefix(LEGACY_PREFIX) {
        let mut at = 0;
        let crate_name = take_identifier(rest.as_bytes(), &mut at)?;
        return Some((crate_name, rest[at..].to_owned()));
    }
    let mut at = RUST_V0_PREFIX.len();
    if !symbol.starts_with(RUST_V0_PREFIX) {
        return None;
    }
    loop {
        match *bytes.get(at)? {
            b'N' => at += NAMESPACE_TAG_BYTES,
            b'M' | b'X' | b'Y' => {
                at += 1;
                skip_disambiguator(bytes, &mut at)?;
            }
            b'C' => {
                at += 1;
                skip_disambiguator(bytes, &mut at)?;
                let crate_name = take_identifier(bytes, &mut at)?;
                return Some((crate_name, symbol[at..].to_owned()));
            }
            _ => return None,
        }
    }
}

/// The identifier that a length and then its name spell at `at`, past the `_` that may follow the
/// length.
fn take_identifier(bytes: &[u8], at: &mut usize) -> Option<String> {
    let start = *at;
    while *at < bytes.len() && bytes[*at].is_ascii_digit() {
        *at += 1;
    }
    let length: usize = std::str::from_utf8(&bytes[start..*at]).ok()?.parse().ok()?;
    if bytes.get(*at) == Some(&b'_') {
        *at += 1;
    }
    let ident = std::str::from_utf8(bytes.get(*at..*at + length)?)
        .ok()?
        .to_owned();
    *at += length;
    Some(ident)
}

/// Skips a v0 disambiguator at `at`: an `s` and its digits, up to the `_` after them, when there is one.
fn skip_disambiguator(bytes: &[u8], at: &mut usize) -> Option<()> {
    if bytes.get(*at) == Some(&b's') {
        while *bytes.get(*at)? != b'_' {
            *at += 1;
        }
        *at += 1;
    }
    Some(())
}

/// Whether a dump carries the static or thread-local `symbol` (`UNDUMPED`).
pub(super) fn dumped_symbol(symbol: &str) -> bool {
    let Some((crate_name, rest)) = rust_path(symbol) else {
        return false;
    };
    !UNDUMPED.iter().any(|path| {
        path[0] == crate_name
            && path[1..]
                .iter()
                .all(|ident| rest.contains(&format!("{}{ident}", ident.len())))
    })
}
