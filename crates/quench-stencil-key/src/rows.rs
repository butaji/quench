/// The build script formats each symbol and its invocation into the same
/// buffer. Keep the repeated string appends in the optimized projection.
pub struct RowSource<'a>(pub &'a mut String);

impl std::fmt::Write for RowSource<'_> {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0.push_str(text);
        Ok(())
    }
}

impl RowSource<'_> {
    /// Generated invocations use single separators and a final newline.
    /// Check the grammar while replacing newlines so LLVM can vectorize both.
    pub fn tokens(source: &str) -> Vec<u8> {
        let bytes = source.as_bytes();
        let Some(body) = bytes.strip_suffix(b"\n") else {
            return super::tokens(bytes);
        };
        let mut out = body.to_vec();
        let mut fallback = bytes[0] <= b' ';
        for (byte, &next) in out.iter_mut().zip(&bytes[1..]) {
            let value = *byte;
            fallback |= (value == b'/') | (value == b'"') | (value == b'\'');
            fallback |= (value < b' ') & (value != b'\n');
            fallback |= (value <= b' ') & (next <= b' ');
            *byte = if value == b'\n' { b' ' } else { value };
        }
        if fallback { super::tokens(bytes) } else { out }
    }
}

#[test]
fn row_projection_agrees_with_rust_tokens() {
    let check = |text: &str| {
        assert_eq!(
            RowSource::tokens(text),
            super::tokens(text.as_bytes()),
            "{text:?}"
        );
    };
    for text in [
        "",
        "\n",
        "row",
        "  first\n",
        "r#\"α  β\"#\n",
        "a /* b */ c\n",
        "a // b\nc\n",
    ] {
        check(text);
    }
    // Exercise every adjacent ASCII pair inside a vector and at its tail.
    for a in 0..=u8::MAX / 2 {
        for b in 0..=u8::MAX / 2 {
            check(&format!(
                "mod unit_0 {{\nuse super::*;\n{}{}x\n{}{}\n",
                char::from(a),
                char::from(b),
                char::from(a),
                char::from(b)
            ));
        }
    }
}
