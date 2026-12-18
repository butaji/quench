//! The strict syntax of generated shard-instance files and a batch-safe combiner.
//!
//! Keep this parser limited to the generator's `unit` wrappers and row invocations. Any future
//! grammar extension falls back to isolated discovery until this parser and its root accounting
//! understand that form.

use std::fmt::Write as _;

/// Combines generated files, preserving each row body and returning its physical roots separately
/// for per-input key projection. Unit wrappers are renumbered in source order.
pub(super) fn combine<'a>(first: &'a str, second: &'a str) -> Option<(String, [Vec<&'a str>; 2])> {
    let mut combined = String::with_capacity(first.len() + second.len());
    let mut next_unit = 0;
    let first_roots = append(first, &mut combined, &mut next_unit)?;
    let second_roots = append(second, &mut combined, &mut next_unit)?;
    if first_roots.is_empty() || second_roots.is_empty() {
        return None;
    }
    Some((combined, [first_roots, second_roots]))
}

fn append<'a>(source: &'a str, output: &mut String, next_unit: &mut usize) -> Option<Vec<&'a str>> {
    if source.is_empty() || !source.ends_with('\n') {
        return None;
    }
    let mut lines = source.split_inclusive('\n');
    let mut roots = Vec::new();
    let mut unit = 0;
    while let Some(header) = lines.next() {
        if header != format!("mod unit_{unit} {{\n") || lines.next()? != "use super::*;\n" {
            return None;
        }
        writeln!(output, "mod unit_{} {{", *next_unit).ok()?;
        output.push_str("use super::*;\n");
        let mut closed = false;
        for line in lines.by_ref() {
            if line == "}\n" {
                closed = true;
                break;
            }
            roots.push(row_root(line)?);
            output.push_str(line);
        }
        if !closed {
            return None;
        }
        output.push_str("}\n");
        unit += 1;
        *next_unit += 1;
    }
    Some(roots)
}

fn row_root(line: &str) -> Option<&str> {
    let row = line.strip_prefix("stencil_row!(")?.strip_suffix(");\n")?;
    let (name, body) = row.split_once(',')?;
    let mut bytes = name.bytes();
    let first = bytes.next()?;
    if !(first.is_ascii_alphabetic() || first == b'_')
        || !bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        || body.trim().is_empty()
    {
        return None;
    }
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::combine;

    const FIRST: &str = "mod unit_0 {\nuse super::*;\nstencil_row!(row_a, s, run_a(s));\n}\n";
    const SECOND: &str = "mod unit_0 {\nuse super::*;\nstencil_row!(row_b, s, run_b(s));\n}\n";
    const THIRD: &str = "mod unit_0 {\nuse super::*;\nstencil_row!(row_c, s, run_c(s));\n}\n";

    #[test]
    fn renumbers_only_wrappers_and_keeps_physical_roots() {
        let (source, [first, second]) = combine(FIRST, SECOND).unwrap();
        assert_eq!(first, ["row_a"]);
        assert_eq!(second, ["row_b"]);
        assert_eq!(source, "mod unit_0 {\nuse super::*;\nstencil_row!(row_a, s, run_a(s));\n}\nmod unit_1 {\nuse super::*;\nstencil_row!(row_b, s, run_b(s));\n}\n");
    }

    #[test]
    fn keeps_multiple_units_in_order() {
        let first = "mod unit_0 {\nuse super::*;\nstencil_row!(row_a, s, run_a(s));\n}\nmod unit_1 {\nuse super::*;\nstencil_row!(row_b, s, run_b(s));\n}\n";
        let (source, [roots, _]) = combine(first, THIRD).unwrap();
        assert_eq!(roots, ["row_a", "row_b"]);
        assert!(
            source.contains("mod unit_2 {\nuse super::*;\nstencil_row!(row_c, s, run_c(s));\n}")
        );
    }

    #[test]
    fn preserves_empty_units_emitted_by_the_generator() {
        let first = "mod unit_0 {\nuse super::*;\n}\nmod unit_1 {\nuse super::*;\nstencil_row!(row_a, s, run_a(s));\n}\n";
        let (source, [roots, _]) = combine(first, SECOND).unwrap();
        assert_eq!(roots, ["row_a"]);
        assert!(source.starts_with("mod unit_0 {\nuse super::*;\n}\nmod unit_1 {"));
    }

    #[test]
    fn rejects_unknown_and_empty_forms() {
        for bad in [
            "",
            "mod unit_0 {\n}\n",
            "mod unit_1 {\nuse super::*;\nstencil_row!(x, s, f(s));\n}\n",
            "mod unit_0 {\nuse super::*;\n}\n",
            "mod unit_0 {\nuse super::*;\nstencil_row!(bad-name, s, f(s));\n}\n",
        ] {
            assert!(combine(bad, SECOND).is_none(), "accepted {bad:?}");
        }
        let (_, [first, second]) = combine(FIRST, FIRST).unwrap();
        assert_eq!(first, second);
    }
}
