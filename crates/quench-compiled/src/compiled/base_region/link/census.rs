//! The body's exit census for the b-jit checks certificate.

use super::*;
use quench_rows::residual::{Certificate, ExitClass, ResidualExit};

/// The body's exit targets and routines (`exit_targets`), certified for the b-jit exits census (`checks_certificate::b_jit_exits`),
/// with the certificate of its classified residual (`certify_exits`).
pub(super) fn certified_exits(
    layout: &Layout,
    (planned, labels): (&[Planned], &[String]),
    body: &[&Planned],
    (g, n): (usize, usize),
    leaves: &mut Leaves,
) -> Result<(Vec<Vec<Target>>, Vec<Vec<u8>>, Certificate), Refusal> {
    let (body_exits, routines) = exit_targets(layout, body, (g, g + n), leaves)?;
    let certificate = certify_exits(layout, body, &body_exits, n);
    certify_exit_kinds(layout, planned, labels, body);
    Ok((body_exits, routines, certificate))
}

/// The body's exits summed by the kind of the row each part belongs to (`labels`) and by what the
/// exit is (`ExitClass`), for the census by row kind (`checks_certificate::b_jit_exit_kinds`).
pub(super) fn certify_exit_kinds(layout: &Layout, planned: &[Planned], labels: &[String], body: &[&Planned]) {
    if labels.is_empty() {
        return;
    }
    let owners = planned
        .iter()
        .enumerate()
        .flat_map(|(k, row)| std::iter::repeat_n(k, row.pre.len() + 1 + row.post.len()));
    let mut kinds = std::collections::BTreeMap::<&str, [usize; 3]>::new();
    for (owner, part) in owners.zip(body) {
        let counts = kinds.entry(row_kind(labels.get(owner).map_or("?", String::as_str))).or_default();
        for exit in &part.exits {
            counts[exit_class(exit).index()] += 1;
        }
    }
    crate::compiled::checks_certificate::b_jit_exit_kinds(layout.id, &kinds);
}

/// A row label splits into its kind and the words after it.
const LABEL_PARTS: usize = 2;

/// What an exit is, as the census counts it: a guard that leaves the code (`Pc`, `At`), the status a
/// helper left with (an effect, `Status`), a fast arm's miss into its helper (`Ahead`). `Entry` and
/// `Return` are leave rows' kinds, which no body row exits to.
pub(super) fn exit_class(exit: &HoleKind) -> ExitClass {
    match exit {
        HoleKind::Pc(_) | HoleKind::At(_) | HoleKind::Entry | HoleKind::Return { .. } => ExitClass::Guard,
        HoleKind::Status => ExitClass::Status,
        HoleKind::Ahead(_) => ExitClass::Miss,
    }
}

/// The variant a Debug `Some(Variant...)` word names.
pub(super) fn some_variant(word: &str) -> Option<&str> {
    let inner = word.strip_prefix("Some(")?;
    inner.split(|c: char| !c.is_alphanumeric() && c != '_').next()
}

/// The kind a row label (`kind heap step`, as Debug) names: its heap row's or step's variant where it
/// has one (a numeric `kind` is only a placeholder then), else its numeric kind.
pub(super) fn row_kind(label: &str) -> &str {
    let mut words = label.splitn(LABEL_PARTS, ' ');
    let kind = words.next().unwrap_or("?");
    let rest = words.next().unwrap_or("");
    rest.split(' ')
        .find_map(some_variant)
        .filter(|name| !name.is_empty())
        .unwrap_or(kind)
}

/// Certifies the body's exit count over its `rows` compiled rows for the b-jit exits census
/// (`checks_certificate::b_jit_exits`), keyed by its function, kind and first PC, and returns the certificate of
/// the residual it classified.
pub(super) fn certify_exits<T>(layout: &Layout, body: &[&Planned], body_exits: &[Vec<T>], rows: usize) -> Certificate {
    let planned = body
        .iter()
        .flat_map(|row| row.exits.iter().map(|exit| ResidualExit::new(exit_class(exit))))
        .collect();
    crate::compiled::checks_certificate::b_jit_exits(
        crate::compiled::checks_certificate::CompiledCode {
            function: layout.id,
            region: matches!(layout.ending, Ending::Region),
            head: layout.entries.first().map_or(0, |&(pc, _)| pc),
        },
        planned,
        body_exits.iter().map(Vec::len).sum(),
        rows,
    )
    .certificate()
}
