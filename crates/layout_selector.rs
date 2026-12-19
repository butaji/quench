//! Section-owner parsing, linker-script literal validation, and clause formatting.

use std::collections::HashSet;
use std::fmt::Write as FmtWrite;

/// A validated literal member of libc.a for an early read-only selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct LibcMember<'a>(&'a str);

impl<'a> LibcMember<'a> {
    pub(super) fn member_name(self) -> &'a str {
        self.0
    }

    pub(super) fn selector(self) -> String {
        format!("*libc.a:{}(.rodata .rodata.*)", self.0)
    }

    pub(super) fn relro_selector(self) -> String {
        format!("*libc.a:{}(.data.rel.ro .data.rel.ro.*)", self.0)
    }

    pub(super) fn text_selector(self) -> String {
        format!("*libc.a:{}(.text .text.*)", self.0)
    }
}

/// The input archive member or object file owning a section row in an LLD map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum SectionOwner<'a> {
    Archive { archive: &'a str, member: &'a str },
    Object(&'a str),
}

impl<'a> SectionOwner<'a> {
    pub(super) fn from_columns(columns: &'a str) -> Option<Self> {
        let token = columns.split_ascii_whitespace().last()?;
        if let Some((archive_path, rest)) = token.split_once('(') {
            let member = rest.strip_suffix(')')?;
            let archive = archive_path.rsplit('/').next()?;
            return (literal_member(archive) && literal_member(member))
                .then_some(Self::Archive { archive, member });
        }
        let object = token.rsplit('/').next()?;
        (object.ends_with(".o") && literal_member(object)).then_some(Self::Object(object))
    }

    pub(super) fn libc_member(self) -> Option<LibcMember<'a>> {
        match self {
            Self::Archive { archive: "libc.a", member } => Some(LibcMember(member)),
            Self::Archive { .. } | Self::Object(_) => None,
        }
    }

    fn write_section(self, section: &str, out: &mut String) {
        match self {
            Self::Archive { archive, member } => {
                writeln!(out, "*{archive}:{member}({section})").expect("write to string");
            }
            Self::Object(member) => {
                writeln!(out, "*{member}({section})").expect("write to string");
            }
        }
    }
}

/// One ranked constant clause key: wildcard for unique section names, owner-qualified otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct ClauseKey<'a> {
    pub(super) owner: Option<SectionOwner<'a>>,
    pub(super) section: &'a str,
}

impl<'a> ClauseKey<'a> {
    pub(super) fn for_section(
        name: &'a str,
        owner: Option<SectionOwner<'a>>,
        unique: &HashSet<&str>,
    ) -> Option<Self> {
        Region::of(name)?;
        if !literal(name) {
            return None;
        }
        if unique.contains(name) {
            return Some(Self { owner: None, section: name });
        }
        if is_merged_pool(name) {
            return None;
        }
        owner.map(|owner| Self { owner: Some(owner), section: name })
    }
}

pub(super) fn is_merged_pool(name: &str) -> bool {
    name.starts_with(".rodata.str") || name.starts_with(".rodata.cst")
}

/// A name a script can spell as a literal pattern: no glob or quoting characters.
pub(super) fn literal(name: &str) -> bool {
    literal_bytes(name, false)
}

pub(super) fn literal_member(name: &str) -> bool {
    literal_bytes(name, true)
}

fn literal_bytes(name: &str, allow_hyphen: bool) -> bool {
    !name.is_empty()
        && name.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b'.' | b'_' | b'$')
                || (allow_hyphen && byte == b'-')
        })
}

/// The constant output sections whose input sections the projection orders.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Region {
    Relocated,
    Constant,
}

impl Region {
    /// Claim RELRO first, as the trained script did.
    pub(super) const ALL: [Self; 2] = [Self::Relocated, Self::Constant];

    pub(super) fn section(self) -> &'static str {
        match self {
            Self::Constant => ".rodata",
            Self::Relocated => ".data.rel.ro",
        }
    }

    pub(super) fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|region| name.starts_with(region.section()))
    }
}

/// Deduplicated float/SIMD constant pools placed at the start of `.rodata`.
pub(super) const MERGED_CONSTANTS: &str = "*(.rodata.cst4 .rodata.cst8 .rodata.cst16 .rodata.cst32)";

fn close_wildcard(out: &mut String, wildcard_open: &mut bool) {
    if *wildcard_open {
        out.push_str(") ");
        *wildcard_open = false;
    }
}

pub(super) fn push_clauses(out: &mut String, buckets: &[Vec<ClauseKey<'_>>]) {
    for items in buckets {
        let mut wildcard_open = false;
        for &item in items {
            match item.owner {
                Some(owner) => {
                    close_wildcard(out, &mut wildcard_open);
                    owner.write_section(item.section, out);
                }
                None => {
                    if !wildcard_open {
                        out.push_str("*(\n");
                        wildcard_open = true;
                    }
                    writeln!(out, "{}", item.section).expect("write to string");
                }
            }
        }
        close_wildcard(out, &mut wildcard_open);
    }
}

/// Cold crate archives quarantined at the tail of `.rodata` (before `.quench.stencils_ro`).
const COLD_RODATA_ARCHIVES: &[&str] = &[
    "*libicu_*.rlib:*",
    "*libbrotli*.rlib:*",
    "*libturso_*.rlib:*",
    "*libopenssl_sys*.rlib:*",
    "*libcranelift_*.rlib:*",
    "*libquench_aot*.rlib:*",
    "*libencoding_rs*.rlib:*",
    "*libchrono_tz*.rlib:*",
];

/// Archive holding user-space-only JIT stencil blobs (`PROT_NONE` 4 KiB demand-paged).
pub(super) const STENCILS_ARCHIVE: &str = "*libquench_stencils*.rlib:*";

/// Cold crate archives quarantined at the tail of `.data.rel.ro`.
const COLD_RELRO_ARCHIVES: &[&str] = &[
    "*libchrono_tz*.rlib:*",
    "*libturso_*.rlib:*",
    "*libopenssl_sys*.rlib:*",
    "*libquench_aot*.rlib:*",
    "*libcranelift_*.rlib:*",
    "*libquench_node*.rlib:*",
    "*libicu_*.rlib:*",
];

fn push_region_tail(out: &mut String, region: Region) {
    match region {
        Region::Constant => {
            out.push_str("*(EXCLUDE_FILE(");
            out.push_str(STENCILS_ARCHIVE);
            for archive in COLD_RODATA_ARCHIVES {
                write!(out, " {archive}").expect("write to string");
            }
            out.push_str(") .rodata .rodata.*) ");
            for archive in COLD_RODATA_ARCHIVES {
                write!(out, "{archive}(.rodata .rodata.*) ").expect("write to string");
            }
            write!(
                out,
                ". = ALIGN(4096); __quench_stencils_ro_start = .; {STENCILS_ARCHIVE}(.rodata .rodata.*) . = ALIGN(4096); __quench_stencils_ro_end = .; }}"
            )
            .expect("write to string");
            writeln!(out).expect("write to string");
        }
        Region::Relocated => {
            out.push_str("*(EXCLUDE_FILE(");
            for (idx, archive) in COLD_RELRO_ARCHIVES.iter().enumerate() {
                if idx > 0 {
                    out.push(' ');
                }
                out.push_str(archive);
            }
            out.push_str(") .data.rel.ro .data.rel.ro.*) ");
            for archive in COLD_RELRO_ARCHIVES {
                write!(out, "{archive}(.data.rel.ro .data.rel.ro.*) ").expect("write to string");
            }
            writeln!(out, "}}").expect("write to string");
        }
    }
}

pub(super) fn push_region(
    out: &mut String,
    region: Region,
    inline_early: &str,
    small_prefix: &[Vec<ClauseKey<'_>>],
    small_tail: &[Vec<ClauseKey<'_>>],
    large_buckets: &[Vec<ClauseKey<'_>>],
) {
    let section = region.section();
    write!(out, "{section} : {{ ").expect("write to string");
    if !inline_early.is_empty() {
        write!(out, "{inline_early} ").expect("write to string");
    }
    if region == Region::Constant {
        write!(out, "{MERGED_CONSTANTS} ").expect("write to string");
    }
    push_clauses(out, small_prefix);
    if region == Region::Constant {
        out.push_str("*(.quench.bootstrap_constants_end) ");
    }
    push_clauses(out, small_tail);
    push_clauses(out, large_buckets);
    push_region_tail(out, region);
}
