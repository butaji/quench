//! Shared linker fragment discarding unwind tables on panic=abort Linux targets.

#[allow(dead_code)]
pub(crate) const DISCARD_UNWIND_TABLES: &str = "OVERWRITE_SECTIONS { /DISCARD/ : { *(.eh_frame) *(.eh_frame.*) *(.gcc_except_table) *(.gcc_except_table.*) } }\n";

const MAX_PROFILE_INHERITS: usize = 8;

#[allow(dead_code)]
pub(crate) fn profile_aborts() -> bool {
    if let Ok(flags) = std::env::var("CARGO_ENCODED_RUSTFLAGS") {
        if let Some(aborts) = rustflag_panic(&flags) {
            return aborts;
        }
    }
    if std::env::var("CARGO_CFG_PANIC").as_deref() == Ok("abort") {
        return true;
    }
    cargo_profile_aborts().unwrap_or(false)
}

#[allow(dead_code)]
fn rustflag_panic(flags: &str) -> Option<bool> {
    let mut found = None;
    for arg in flags.split('\x1f') {
        if matches!(arg, "panic=abort" | "-Cpanic=abort") {
            found = Some(true);
        } else if matches!(arg, "panic=unwind" | "-Cpanic=unwind") {
            found = Some(false);
        }
    }
    found
}

#[allow(dead_code)]
fn cargo_profile_aborts() -> Option<bool> {
    let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR")?;
    let out_dir = std::env::var_os("OUT_DIR")?;
    let mut profile = profile_name(std::path::Path::new(&out_dir))?.to_owned();
    let toml = std::fs::read_to_string(std::path::Path::new(&manifest_dir).join("../../Cargo.toml")).ok()?;
    for _ in 0..MAX_PROFILE_INHERITS {
        let (panic, inherits) = parse_profile_section(&toml, &profile);
        if let Some(aborts) = panic {
            return Some(aborts);
        }
        profile = inherits?;
    }
    None
}

#[allow(dead_code)]
fn profile_name(out_dir: &std::path::Path) -> Option<&str> {
    let build = out_dir
        .ancestors()
        .find(|path| path.file_name() == Some(std::ffi::OsStr::new("build")))?;
    match build.parent()?.file_name()?.to_str()? {
        "debug" => Some("dev"),
        other => Some(other),
    }
}

#[allow(dead_code)]
fn parse_profile_section(toml: &str, name: &str) -> (Option<bool>, Option<String>) {
    let header = format!("[profile.{name}]");
    let mut in_section = false;
    let mut inherits = None;
    for raw in toml.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') {
            if in_section {
                break;
            }
            in_section = line == header;
            continue;
        }
        let Some((key, val)) = in_section.then(|| line.split_once('=')).flatten() else {
            continue;
        };
        let clean = val.trim().trim_matches('"');
        match key.trim() {
            "panic" => return (Some(clean == "abort"), inherits),
            "inherits" if !clean.is_empty() => inherits = Some(clean.to_owned()),
            _ => {}
        }
    }
    (None, inherits)
}
