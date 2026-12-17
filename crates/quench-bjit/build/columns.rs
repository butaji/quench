//! One table format for populated libraries and metadata checks.
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};

/// The stencil libraries of an x86-64 build: the table's name and the `-C target-cpu` it is built for. Another
/// target has the baseline table alone, which also names the second.
pub(super) const VARIANTS: [(&str, Option<&str>); 2] =
    [("BASELINE", Some("x86-64-v2")), ("V3", Some("x86-64-v3"))];

/// What `checks` counted over a library's rows: the rows that keep a stack frame, and those whose hot path
/// does not end in the continuation jump.
#[derive(Clone, Copy, Default)]
pub(super) struct Counts {
    pub(super) framed: usize,
    pub(super) unchained: usize,
}

pub(super) const COLUMNS: [&str; 4] = ["index", "names", "code", "relocs"];

/// Emit the binary columns and the size gate's report in a single traversal.
pub(super) fn library_source<'a>(
    out: &Path,
    table: &str,
    counts: Counts,
    names: impl Iterator<Item = &'a str>,
    emit: impl FnOnce(
        &mut [BufWriter<fs::File>; COLUMNS.len()],
        &mut BufWriter<fs::File>,
    ) -> std::io::Result<()>,
) -> String {
    let column = |name| (name, out.join(format!("stencils_{table}_{name}.bin")));
    let parts = COLUMNS.map(column);
    let writer = |path: &Path| BufWriter::new(fs::File::create(path).unwrap());
    let mut files = parts.each_ref().map(|(_, path)| writer(path));
    let mut sizes = writer(&out.join(format!("stencils_{table}_sizes.txt")));
    emit(&mut files, &mut sizes).unwrap();
    for file in files.iter_mut().chain([&mut sizes]) {
        file.flush().unwrap();
    }
    let parts = parts
        .map(|(name, file)| format!("{name}: include_bytes!({file:?})"))
        .join(", ");
    // One 28-byte index record per row. Keep each search within about
    // one 4 KiB page of records. Emit only the splits between blocks.
    const BLOCK_ROWS: usize = 128;
    let splits: String = names
        .enumerate()
        .step_by(BLOCK_ROWS)
        .skip(1)
        .map(|(row, name)| format!("quench_bjit::rustc::Split::new({row}, {name:?}),"))
        .collect();
    let Counts { framed, unchained } = counts;
    format!(
        "pub(crate) static {table}: RawLibrary = RawLibrary {{ stencils_with_stack_frame: {framed}, stencils_not_ending_in_continuation: {unchained}, splits: &[{splits}], {parts} }};\n"
    )
}

/// A target or metadata check without stencils needs only empty tables.
pub(super) fn write_empty_table(out: &Path, table: &Path) {
    fs::write(
        table,
        VARIANTS
            .map(|(name, _)| {
                library_source(out, name, Counts::default(), std::iter::empty(), |_, _| {
                    Ok(())
                })
            })
            .concat(),
    )
    .unwrap();
}
