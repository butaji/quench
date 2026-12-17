//! Input section identities shared by layout training and link-time projection.

/// A relocated constant belongs in RELRO even on a fixed-address link.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Relocated,
    Constant,
}

impl Region {
    // Claim RELRO before the longer constant list, so lld can skip those inputs.
    pub const ALL: [Self; 2] = [Self::Relocated, Self::Constant];

    pub fn name(self) -> &'static str {
        match self {
            Self::Constant => ".rodata",
            Self::Relocated => ".data.rel.ro",
        }
    }
}

/// Accept only literal names of immutable input sections.
pub fn selector(name: &str) -> Option<Region> {
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))
    {
        return None;
    }
    Region::ALL.into_iter().find(|r| {
        name.strip_prefix(r.name())
            .is_some_and(|s| s.starts_with('.') && s.len() > 1)
    })
}

/// Split an LLD map row at its final archive(member):(section) boundary.
pub fn map_input(line: &str) -> Option<(&str, &str)> {
    line.strip_suffix(')')?.rsplit_once(":(")
}

/// LLVM appends a per-link numeric promotion suffix. Retain the entire
/// constant identity, including the crate or anonymous hash and local index.
/// Only a previously rendered profile can contain the suffix pattern.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Entry<'a> {
    Exact(&'a str),
    Promoted(&'a str),
    Boundary(&'a str),
}

impl<'a> Entry<'a> {
    pub fn input(name: &'a str) -> Self {
        match name.rsplit_once(".llvm.") {
            Some((base, id))
                if selector(base).is_some()
                    && !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_digit()) =>
            {
                Self::Promoted(base)
            }
            _ => Self::Exact(name),
        }
    }

    pub fn profile(name: &'a str) -> Option<(Region, Self)> {
        if let Some(base) = name.strip_suffix(".llvm.*") {
            return Some((selector(base)?, Self::Promoted(base)));
        }
        Some((selector(name)?, Self::input(name)))
    }
}
