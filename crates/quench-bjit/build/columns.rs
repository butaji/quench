//! One table format for populated libraries and metadata checks.
use std::{
    fs,
    io::{self, BufWriter, Read, Seek, Write},
    path::{Path, PathBuf},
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

/// Match each buffered block against the previous generation. The file
/// cursor advances over equal bytes without writing or changing its mtime.
pub(super) struct Column {
    file: fs::File,
    remaining: u64,
}

pub(super) type Writer = BufWriter<Column>;

impl Column {
    const BLOCK: usize = 8 * 1024;

    fn open(path: &Path) -> io::Result<Writer> {
        let file = fs::File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        let remaining = file.metadata()?.len();
        Ok(BufWriter::with_capacity(Self::BLOCK, Self { file, remaining }))
    }

    fn finish(writer: Writer) -> io::Result<()> {
        let Self { mut file, remaining } = writer.into_inner()?;
        if remaining != 0 {
            let end = file.stream_position()?;
            file.set_len(end)?;
        }
        Ok(())
    }
}

impl Write for Column {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.remaining == 0 {
            return self.file.write(bytes);
        }
        let len = bytes.len().min(Self::BLOCK);
        let block = &bytes[..len];
        if len as u64 <= self.remaining {
            let mut old = [0; Self::BLOCK];
            self.file.read_exact(&mut old[..len])?;
            self.remaining -= len as u64;
            if old[..len] == *block {
                return Ok(len);
            }
            self.file.seek_relative(-(len as i64))?;
        } else {
            self.remaining = 0;
        }
        self.file.write_all(block)?;
        Ok(len)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Both generation and validation traverse the same files in column order.
pub(super) fn paths(out: &Path, table: &str) -> ([(&'static str, PathBuf); COLUMNS.len()], PathBuf) {
    let parts = COLUMNS.map(|name| (name, out.join(format!("stencils_{table}_{name}.bin"))));
    (parts, out.join(format!("stencils_{table}_sizes.txt")))
}

/// Emit the binary columns and the size gate's report in a single traversal.
pub(super) fn library_source<'a>(
    out: &Path,
    table: &str,
    counts: Counts,
    names: impl Iterator<Item = &'a str>,
    emit: impl FnOnce(
        &mut [Writer; COLUMNS.len()],
        &mut Writer,
    ) -> std::io::Result<()>,
) -> String {
    let (parts, sizes) = paths(out, table);
    let writer = |path: &Path| Column::open(path).unwrap();
    let mut files = parts.each_ref().map(|(_, path)| writer(path));
    let mut sizes = writer(&sizes);
    emit(&mut files, &mut sizes).unwrap();
    for file in files.into_iter().chain([sizes]) {
        Column::finish(file).unwrap();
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
    super::build_write::write_if_changed(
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    #[test]
    fn columns_preserve_equal_blocks_and_replace_changed_or_missing_bytes() {
        let path = std::env::temp_dir().join(format!("quench-column-{}", std::process::id()));
        let publish = |bytes: &[u8]| {
            let mut output = Column::open(&path).unwrap();
            output.write_all(bytes).unwrap();
            Column::finish(output).unwrap();
            assert_eq!(fs::read(&path).unwrap(), bytes);
        };
        let mut bytes = vec![1; Column::BLOCK * 3 + 1];
        publish(&bytes);
        fs::File::options().write(true).open(&path).unwrap().set_modified(UNIX_EPOCH).unwrap();
        let stamp = || path.metadata().unwrap().modified().unwrap();
        let unchanged = stamp();
        publish(&bytes);
        assert_eq!(stamp(), unchanged);
        bytes[Column::BLOCK] = 0;
        publish(&bytes);
        publish(&bytes[..Column::BLOCK]);
        publish(&bytes);
        publish(&[]);
        fs::remove_file(path).unwrap();
    }
}
