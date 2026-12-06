//! Delta debugging over a program's lines (Zeller and Hildebrandt, "Simplifying and Isolating Failure-Inducing
//! Input", TSE 2002). Each statement renders on its own line, so dropping lines drops statements; a drop that
//! breaks the syntax fails alike in every mode and is rejected by the predicate like any other.

/// A split divides the lines into at least two chunks, so each chunk has a complement to test.
const MIN_CHUNKS: usize = 2;
/// Chunks multiply by this when no complement fails, refining the split.
const REFINE_FACTOR: usize = 2;
/// Fewer lines than this leave no split to make.
const MIN_LINES: usize = 2;

/// The smallest subset of `lines` found on which `still_fails` holds; `lines` must satisfy it.
pub fn minimize(
    mut lines: Vec<String>,
    still_fails: &mut impl FnMut(&[String]) -> bool,
) -> Vec<String> {
    let mut chunks = MIN_CHUNKS;
    while lines.len() >= MIN_LINES {
        let size = lines.len().div_ceil(chunks);
        match (0..chunks)
            .find_map(|chunk| complement_failing(&lines, chunk * size, size, still_fails))
        {
            Some(smaller) => {
                lines = smaller;
                chunks = (chunks - 1).max(MIN_CHUNKS);
            }
            None if size == 1 => break,
            None => chunks = (chunks * REFINE_FACTOR).min(lines.len()),
        }
    }
    lines
}

fn complement_failing(
    lines: &[String],
    start: usize,
    size: usize,
    still_fails: &mut impl FnMut(&[String]) -> bool,
) -> Option<Vec<String>> {
    if start >= lines.len() {
        return None;
    }
    let end = (start + size).min(lines.len());
    let rest: Vec<String> = lines[..start]
        .iter()
        .chain(&lines[end..])
        .cloned()
        .collect();
    still_fails(&rest).then_some(rest)
}

#[cfg(test)]
mod tests {
    #[test]
    fn keeps_only_the_lines_the_failure_needs() {
        let lines: Vec<String> = (0..20).map(|n| n.to_string()).collect();
        let mut fails =
            |kept: &[String]| kept.contains(&"3".to_owned()) && kept.contains(&"17".to_owned());
        assert_eq!(super::minimize(lines, &mut fails), ["3", "17"]);
    }
}
