//! The DSL manifest (`dsl/modules.txt`): the QuenchCode modules in load order, one `KIND NAME`
//! per line. The build script reads it for the built-in lists and `dsl` reads it under `qc-live`.

/// What a module is loaded for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A production module, loaded by every machine in order.
    Source,
    /// A test-support module, loaded after boot on the test machines.
    Support,
    /// A test module, run on a fresh test machine.
    Test,
    /// A long test module: run by `--test --all` and the cargo test, or when named.
    Slow,
}

/// One manifest line: the module's kind and its name (its file under `dsl/`, without `.qc`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub kind: Kind,
    pub name: &'a str,
}

/// The entries of `text` in order. `#` starts a comment. `Err` names the first malformed line.
pub fn parse(text: &str) -> Result<Vec<Entry<'_>>, String> {
    let mut entries = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.find('#').map_or(raw, |at| &raw[..at]).trim();
        if line.is_empty() {
            continue;
        }
        let entry = entry(line).ok_or_else(|| format!("modules.txt line {}: expected `KIND NAME`, got `{line}`", index + 1))?;
        entries.push(entry);
    }
    Ok(entries)
}

fn entry(line: &str) -> Option<Entry<'_>> {
    let (word, name) = line.split_once(char::is_whitespace)?;
    let kind = match word {
        "module" => Kind::Source,
        "support" => Kind::Support,
        "test" => Kind::Test,
        "slow" => Kind::Slow,
        _ => return None,
    };
    let name = name.trim();
    (!name.is_empty()).then_some(Entry { kind, name })
}

#[cfg(test)]
mod tests {
    use super::{Entry, Kind, parse};

    #[test]
    fn parses_kinds_in_order_and_skips_comments() {
        let text = "# head\nmodule a # trailing\n\nsupport b\ntest tests/c\nslow tests/d\n";
        let entries = parse(text).expect("well formed");
        assert_eq!(
            entries,
            [Entry { kind: Kind::Source, name: "a" }, Entry { kind: Kind::Support, name: "b" }, Entry { kind: Kind::Test, name: "tests/c" }, Entry { kind: Kind::Slow, name: "tests/d" }]
        );
    }

    #[test]
    fn names_the_malformed_line() {
        assert_eq!(parse("module a\nbogus b\n").unwrap_err(), "modules.txt line 2: expected `KIND NAME`, got `bogus b`");
        assert!(parse("module\n").is_err());
    }
}
