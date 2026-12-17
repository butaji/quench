use super::*;

pub(super) struct Section {
    pub(super) region: Region,
    pub(super) name: String,
    pub(super) size: u64,
}

/// lld map rows are VMA, LMA, size, alignment and archive(member):(section).
/// The linker's own merged string and constant pools have no input selector.
pub(super) fn input(line: &str) -> Option<(u64, Section)> {
    let (prefix, name) = map_input(line)?;
    if prefix.ends_with("<internal>") {
        return None;
    }
    let region = selector(name)?;
    let mut columns = prefix.split_ascii_whitespace();
    let start = quench_symbols::hex(columns.next()?)?;
    let size = quench_symbols::hex(columns.nth(1)?)?;
    (size != 0).then(|| {
        (
            start,
            Section {
                region,
                name: name.to_owned(),
                size,
            },
        )
    })
}
