//! The row table a dumped body writes beside its code (`jit-dump`).

use super::*;

/// The row table a dumped body writes beside its code (`jit-dump`, `code-NNN.rows`): one line per body row, its hot code
/// range `[start, end)` in the code, the function and frame and bytecode PC its decoded row came from (`Layout::origins`, the
/// frame `-` for the caller's own), and what that row was (`labels`, the decoded row's kind, heap and step). A row's cold part
/// is placed after the hot code and is not in its range, so its cost shows as unmapped. Empty unless `labels` is.
pub(super) fn row_map(
    layout: &Layout,
    planned: &[Planned],
    labels: &[String],
    (offsets, g): (&[usize], usize),
    body: &[&Planned],
) -> String {
    if labels.is_empty() {
        return String::new();
    }
    let owners = planned
        .iter()
        .enumerate()
        .flat_map(|(k, row)| std::iter::repeat_n(k, row.pre.len() + 1 + row.post.len()));
    let mut text = String::new();
    for (i, (owner, part)) in owners.zip(body).enumerate() {
        let start = offsets[g + i];
        let (frame, pc) = match layout.origins.get(owner) {
            Some(Origin::Caller(pc)) => (String::from("-"), *pc),
            Some(Origin::Inlined { frame, pc }) => (frame.to_string(), *pc),
            None => (String::from("-"), u32::MAX),
        };
        let label = labels.get(owner).map_or("", String::as_str);
        text.push_str(&format!(
            "{start}\t{}\t{}\t{frame}\t{pc}\t{label}\n",
            start + part.stencil.hot_len,
            layout.id,
        ));
    }
    text
}
