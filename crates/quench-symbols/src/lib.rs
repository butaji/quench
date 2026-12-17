//! Shared symbol input for link-layout tools. The tools read only `nm` and
//! profiler output, so they depend on nothing of the engine: as bins of `quench-wasm-test` they built that
//! package's library and the whole runtime graph under its feature set (7 min) to train a link order.

/// The exit status of a usage error.
pub const USAGE_EXIT: u8 = 2;

/// The radix of the hexadecimal addresses `nm`, `objdump`, lld and Lackey print, without a prefix.
const HEX_RADIX: u32 = 16;

/// Parses a hexadecimal address word.
pub fn hex(word: &str) -> Option<u64> {
    u64::from_str_radix(word, HEX_RADIX).ok()
}

/// Writes `lines`, each ended by a newline, to `path`.
pub fn write_lines(path: &str, lines: &[&str]) -> std::io::Result<()> {
    std::fs::write(path, lines.join("\n") + "\n")
}

/// The mangling prefix of Rust symbols (v0).
pub const RUST_SYMBOL_PREFIX: &str = "_R";

/// `nm` symbol kinds that name code.
pub const CODE_KINDS: &[&str] = &["t", "T", "w", "W"];

/// One owned nm output. Training borrows names from it, while BOLT needs
/// the original table order to number local copies.
pub struct CodeTable(String);

/// GNU nm omits the size field for zero-sized symbols. Such labels still
/// participate in link order, but cannot own instruction samples.
pub struct CodeSymbol<'a> {
    pub address: &'a str,
    pub size: Option<&'a str>,
    pub local: bool,
    pub name: &'a str,
}

impl CodeTable {
    pub fn read(binary: &str) -> Result<Self, String> {
        let output = std::process::Command::new("nm")
            .args(["-p", "-S", "--defined-only", binary])
            .output()
            .map_err(|error| format!("nm: {error}"))?;
        if !output.status.success() {
            return Err(format!("nm: {}", String::from_utf8_lossy(&output.stderr)));
        }
        String::from_utf8(output.stdout)
            .map(Self)
            .map_err(|error| error.to_string())
    }

    pub fn code(&self) -> impl Iterator<Item = CodeSymbol<'_>> {
        code_symbols(&self.0)
    }
}

/// Sized and unsized code symbols in nm order, including complete demangled names.
pub fn code_symbols(listing: &str) -> impl Iterator<Item = CodeSymbol<'_>> {
    listing.lines().filter_map(|line| {
        let mut rest = line.trim_start();
        let mut field = || {
            let (word, suffix) = rest.split_once(char::is_whitespace)?;
            rest = suffix.trim_start();
            Some(word)
        };
        let address = field()?;
        let next = field()?;
        let (size, kind) = if next.len() == 1 {
            (None, next)
        } else {
            (Some(next), field()?)
        };
        if rest.is_empty() || !CODE_KINDS.contains(&kind) {
            return None;
        }
        Some(CodeSymbol {
            address,
            size,
            local: kind == "t",
            name: rest,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demangled_names_preserve_spaces_after_the_kind() {
        let code = code_symbols(" 0010  0020  t  <A as B>::method")
            .next()
            .unwrap();
        assert_eq!(code.name, "<A as B>::method");
        assert!(code.local);
    }

    #[test]
    fn sized_functions_and_labels_keep_table_order() {
        let table = CodeTable("0010 000a t z\n0020 D data\n0030 T a\n0040 0001 W z".into());
        let code: Vec<_> = table.code().map(|s| (s.name, s.size, s.local)).collect();
        assert_eq!(
            code,
            [
                ("z", Some("000a"), true),
                ("a", None, false),
                ("z", Some("0001"), false)
            ]
        );
    }
}
