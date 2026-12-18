//! The matcher against lua5.4's `string.find` results: `start|end|captures`, or `nil`, or `error`.

use super::*;

/// The result of `find` rendered as lua5.4 prints it.
fn render(src: &[u8], pat: &[u8]) -> String {
    match find(src, pat, 0) {
        Err(_) => "error".to_string(),
        Ok(None) => "nil".to_string(),
        Ok(Some(m)) => {
            let mut parts = vec![(m.start + 1).to_string(), m.end.to_string()];
            for c in m.captures() {
                parts.push(match *c {
                    Capture::Span { start, end } => String::from_utf8_lossy(&src[start..end]).into_owned(),
                    Capture::Position(p) => (p + 1).to_string(),
                });
            }
            parts.join("|")
        }
    }
}

#[test]
fn find_matches_like_lua() {
    let cases: &[(&str, &str, &str)] = &[
        ("hello world", "o w", "5|7"),
        ("hello world", "(o)(%s)(w)", "5|7|o| |w"),
        ("hello", "l+", "3|4"),
        ("hello", "l*", "1|0"),
        ("hello", "x*", "1|0"),
        ("hello", "h.-l", "1|3"),
        ("hello", "h.*l", "1|4"),
        ("abc123def", "%d+", "4|6"),
        ("abc123def", "%a+", "1|3"),
        ("  x  ", "^%s*(.-)%s*$", "1|5|x"),
        ("key = value", "(%w+)%s*=%s*(%w+)", "1|11|key|value"),
        ("f(a(b)c)d", "%b()", "2|8"),
        ("THE (quick) fox", "%f[%a]%a+", "1|3"),
        ("hello", "()ll()", "3|4|3|5"),
        ("abcabc", "(abc)%1", "1|6|abc"),
        ("abcab", "(abc)%1", "nil"),
        ("[x]", "%[(.)%]", "1|3|x"),
        ("a.b", "%.", "2|2"),
        ("a-b", "[%-]", "2|2"),
        ("a]b", "[]]", "2|2"),
        ("a^b", "[%^]", "2|2"),
        ("x^y", "[^%a]", "2|2"),
        ("zz", "[a-c]", "nil"),
        ("b", "[a-c]", "1|1"),
        ("abc", "^b", "nil"),
        ("abc", "c$", "3|3"),
        ("a$c", "a$c", "1|3"),
        ("", "", "1|0"),
        ("abc", "", "1|0"),
        ("abc", "$", "4|3"),
        ("aaa", "a-$", "1|3"),
        ("hello", "xyz", "nil"),
        ("x=1,y=2", "(%a)=(%d)", "1|3|x|1"),
        ("hello world from lua", "%f[%w]%w+$", "18|20"),
        ("  ", "%S", "nil"),
        ("tab\x09here", "%c", "4|4"),
        ("A1b2", "%u%d%l", "1|3"),
        ("0xFF", "%x+", "1|1"),
        ("a,b;c", "[,;]", "2|2"),
        ("aXb", "%U", "1|1"),
        ("aaa", "a?a?a?a", "1|3"),
        ("x", "x?y?", "1|1"),
        ("((()))", "%b()", "1|6"),
        ("ab", "(a)(b)()", "1|2|a|b|3"),
        ("a", "(a", "error"),
        ("a", "%", "error"),
        ("a", "[a", "error"),
        ("a", "%b", "error"),
        ("a", "%1", "error"),
        ("a", "(a)%2", "error"),
        ("a", "%f", "error"),
    ];
    for &(s, p, want) in cases {
        assert_eq!(render(s.as_bytes(), p.as_bytes()), want, "find {s:?} {p:?}");
    }
}

#[test]
fn anchors_and_empty_patterns() {
    assert_eq!(render(b"abc", b"^a"), "1|1");
    assert_eq!(render(b"abc", b"^b"), "nil");
    assert_eq!(match_here(b"abc", b"b", 1).unwrap().map(|m| m.end), Some(2));
}
