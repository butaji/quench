//! Linking an image: its emitted object beside the support object this compiler carries, stripped of what no run
//! reads.
use object::elf::ELFMAG as ELF_MAGIC;
use std::{fs, path::Path, process::Command};

/// The support object, compiled for the target this compiler runs on (`build.rs`).
#[cfg(not(quench_check))]
const SUPPORT: Result<&[u8], &str> =
    Ok(include_bytes!(concat!(env!("OUT_DIR"), "/quench_replay.o")));
#[cfg(quench_check)]
const SUPPORT: Result<&[u8], &str> = Err("metadata checks cannot link native images");

/// Links `object`, whose entry is `main`, with the support object this compiler carries at
/// `output`, stripped of symbols unless `QUENCH_KEEP_SYMBOLS` keeps them, and without sections no call reaches.
pub(super) fn link_object(
    plan: &super::projection::Plan,
    output: &Path,
    work: &Path,
) -> Result<(), String> {
    let object = plan.residual();
    let bytes = SUPPORT?;
    let (entry, support) = (work.join("image.o"), work.join("replay_support.o"));
    fs::write(&entry, object).map_err(|error| format!("{}: {error}", entry.display()))?;
    fs::write(&support, bytes).map_err(|error| format!("{}: {error}", support.display()))?;
    run_linker(&entry, &support, output)?;
    strip_section_headers(output);
    Ok(())
}

/// Links `entry` and `support` at `output`: with the linker `cc` ran at build time, while its
/// files are there, else with `cc` itself.
fn run_linker(entry: &Path, support: &Path, output: &Path) -> Result<(), String> {
    if let Some((linker, arguments)) = STRICT_LINK.linker.filter(|(linker, arguments)| {
        std::iter::once(linker)
            .chain(arguments.iter())
            .all(|word| !word.starts_with('/') || Path::new(word).exists())
    }) {
        let mut link = Command::new(linker);
        for argument in arguments {
            if *argument == STRICT_LINK.output {
                link.arg(output);
            } else if *argument == STRICT_LINK.input {
                link.arg(entry).arg(support);
            } else {
                link.arg(argument);
            }
        }
        link.args(strip_flag());
        if quench_runtime::native_link::checked_output(&mut link, "image link").is_ok() {
            return Ok(());
        }
    }
    let mut cc = Command::new(std::env::var_os("CC").unwrap_or_else(|| "cc".into()));
    cc.arg("-o")
        .arg(output)
        .arg(entry)
        .arg(support)
        .args(STRICT_LINK.options)
        .args(strip_flag());
    quench_runtime::native_link::checked_output(&mut cc, "image link")?;
    Ok(())
}

/// Drops the section table of a stripped bare image: the loader maps it from the program headers
/// alone, and the table with its names is 1 KB of the file (x86_64, 2026-12-02: 27.1 -> 26.1 KB).
/// A kept symbol table keeps its sections, which `nm` and `size` read. The table is dropped in
/// process, without `objcopy`: the header fields are cleared and the file is cut after its loaded
/// content. Only a size step: an image that is not little-endian ELF64, or an I/O error, leaves
/// the linked image as it is.
fn strip_section_headers(output: &Path) {
    if !super::projection::BARE || strip_flag().is_none() {
        return;
    }
    let Ok(mut image) = fs::read(output) else {
        return;
    };
    if drop_section_table(&mut image).is_some() {
        let _kept_whole = fs::write(output, &image);
    }
}

/// ELF identification: after the magic (`ELF_MAGIC`), the class and data encoding bytes.
const EI_CLASS_AT: usize = 4;
const EI_DATA_AT: usize = 5;
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;

/// ELF64 header fields, by byte offset.
const EHDR_PHOFF_AT: usize = 0x20;
const EHDR_SHOFF_AT: usize = 0x28;
const EHDR_EHSIZE_AT: usize = 0x34;
const EHDR_PHENTSIZE_AT: usize = 0x36;
const EHDR_PHNUM_AT: usize = 0x38;
const EHDR_SHENTSIZE_AT: usize = 0x3A;
const EHDR_SHNUM_AT: usize = 0x3C;
const EHDR_SHSTRNDX_AT: usize = 0x3E;

/// ELF64 program header fields, by offset within one entry.
const PHDR_OFFSET_AT: usize = 0x08;
const PHDR_FILESZ_AT: usize = 0x20;

/// Whether `image` is a little-endian ELF64 file.
fn is_elf64_le(image: &[u8]) -> bool {
    image.starts_with(&ELF_MAGIC)
        && image.get(EI_CLASS_AT) == Some(&ELFCLASS64)
        && image.get(EI_DATA_AT) == Some(&ELFDATA2LSB)
}

/// The little-endian `N`-byte field at `at`, or `None` past the end of `bytes`.
fn read_field<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..)?.first_chunk::<N>().copied()
}

fn read_u64(bytes: &[u8], at: usize) -> Option<u64> {
    read_field(bytes, at).map(u64::from_le_bytes)
}

fn read_u16(bytes: &[u8], at: usize) -> Option<u64> {
    read_field(bytes, at).map(|field| u64::from(u16::from_le_bytes(field)))
}

/// The end of the loaded content of `image`: the ELF header, the program header table and every
/// segment's file bytes, whichever ends last. `None` when `image` is not little-endian ELF64 or
/// its headers do not fit in the file.
fn loaded_end(image: &[u8]) -> Option<u64> {
    if !is_elf64_le(image) {
        return None;
    }
    let phoff = read_u64(image, EHDR_PHOFF_AT)?;
    let phentsize = read_u16(image, EHDR_PHENTSIZE_AT)?;
    let phnum = read_u16(image, EHDR_PHNUM_AT)?;
    let header_end = read_u16(image, EHDR_EHSIZE_AT)?;
    let table_end = phoff.checked_add(phnum.checked_mul(phentsize)?)?;
    (0..phnum).try_fold(table_end.max(header_end), |end, index| {
        let entry = usize::try_from(phoff.checked_add(index.checked_mul(phentsize)?)?).ok()?;
        let segment_end = read_u64(image, entry.checked_add(PHDR_OFFSET_AT)?)?
            .checked_add(read_u64(image, entry.checked_add(PHDR_FILESZ_AT)?)?)?;
        Some(end.max(segment_end))
    })
}

/// Writes the little-endian `value` over the field at `at`, or `None` past the end of `image`.
fn write_field<const N: usize>(image: &mut [u8], at: usize, value: [u8; N]) -> Option<()> {
    *image.get_mut(at..)?.first_chunk_mut::<N>()? = value;
    Some(())
}

/// Clears the section table of the ELF64 little-endian `image` and cuts the file after its loaded
/// content. `None` when that content cannot be found in the file; the caller then writes nothing.
fn drop_section_table(image: &mut Vec<u8>) -> Option<()> {
    let end = usize::try_from(loaded_end(image)?).ok()?;
    if end > image.len() {
        return None;
    }
    write_field(image, EHDR_SHOFF_AT, 0u64.to_le_bytes())?;
    write_field(image, EHDR_SHENTSIZE_AT, 0u16.to_le_bytes())?;
    write_field(image, EHDR_SHNUM_AT, 0u16.to_le_bytes())?;
    write_field(image, EHDR_SHSTRNDX_AT, 0u16.to_le_bytes())?;
    image.truncate(end);
    Some(())
}

/// The linker flag that strips the image's symbol table, unless `QUENCH_KEEP_SYMBOLS` keeps it.
const STRIP_SYMBOLS: &str = "-s";

/// `STRIP_SYMBOLS` where the symbol table is not kept: the image link is the only place the strip is decided.
fn strip_flag() -> Option<&'static str> {
    (!quench_runtime::vm::switches::keep_symbols()).then_some(STRIP_SYMBOLS)
}

/// How an image links, as this compiler's build found it (`build.rs`, `discover_strict_link`).
struct StrictLink {
    /// The `cc` options.
    options: &'static [&'static str],
    /// The placeholders of the output and of the inputs in `linker`'s arguments.
    output: &'static str,
    input: &'static str,
    /// The linker `cc` runs and its arguments, where the build found them.
    linker: Option<(&'static str, &'static [&'static str])>,
}

const STRICT_LINK: StrictLink = include!(concat!(env!("OUT_DIR"), "/strict_link.rs"));
