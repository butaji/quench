use super::{
    code_unit_bytes, contains_code_unit_bytes, literal_finder, normalize_new_unicode_scripts,
    RegExpFlags, Regex, Subject, NEW_UNICODE_SCRIPTS,
};

/// The wide search's required-literal check: an empty literal occurs everywhere, one with a
/// unit past UTF-16 nowhere.
fn contains_code_units(input: &[u16], literal: &[u32]) -> bool {
    literal.is_empty()
        || code_unit_bytes(literal)
            .is_some_and(|needle| contains_code_unit_bytes(input, &literal_finder(&needle)))
}

#[test]
fn code_unit_literals_match_whole_units() {
    let text = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    let literal = |text: &str| text.encode_utf16().map(u32::from).collect::<Vec<_>>();
    assert!(contains_code_units(&text("aé=bc"), &literal("=b")));
    assert!(contains_code_units(&text("aé=bc"), &literal("")));
    assert!(!contains_code_units(&text("aé=bc"), &literal("cb")));
    // Little-endian bytes 01 02 03 00 hold the bytes of 0x0302 across a unit boundary.
    assert!(!contains_code_units(&[0x0201, 0x0003], &[0x0302]));
    assert!(contains_code_units(&[0x0201, 0x0302], &[0x0302]));
    assert!(!contains_code_units(&text("abc"), &[0x1_F600]));
}

#[test]
fn multiline_end_anchor_accepts_crlf_and_other_ecmascript_terminators() {
    let regex = Regex::with_flags(r"^Connection: close\r\n$", RegExpFlags::parse("m").unwrap()).unwrap();
    for subject in [
        "A\r\nConnection: close\r\n\r\n",
        "A\nConnection: close\r\n\n",
        "A\u{2028}Connection: close\r\n\u{2028}",
        "A\u{2029}Connection: close\r\n\u{2029}",
    ] {
        assert!(regex.find_from(subject, 0).next().is_some(), "{subject:?}");
    }
}

#[test]
fn new_unicode_script_normalization_borrows_unrelated_patterns() {
    for pattern in [r"\s+", r"\p{Letter}", r"\p{Script=Latin}"] {
        assert!(matches!(
            normalize_new_unicode_scripts(pattern),
            std::borrow::Cow::Borrowed(_)
        ));
    }
}

#[test]
fn new_unicode_script_aliases_keep_their_ranges() {
    for script in NEW_UNICODE_SCRIPTS {
        let character = char::from_u32(script.ranges[0].0).unwrap().to_string();
        for alias in script.aliases {
            let positive =
                Regex::with_flags(&format!(r"\p{{Script={alias}}}"), RegExpFlags::parse("u").unwrap()).unwrap();
            assert!(
                positive.find_from(&character, 0).next().is_some(),
                "positive property did not match {alias}"
            );

            let negative =
                Regex::with_flags(&format!(r"\P{{Script={alias}}}"), RegExpFlags::parse("u").unwrap()).unwrap();
            assert!(
                negative.find_from(&character, 0).next().is_none(),
                "negative property matched {alias}"
            );
        }
    }
}

#[test]
fn case_insensitive_ranges_match_members_not_folded_endpoints() {
    // U+03CE folds to U+038F, below the range's start: folding the endpoints empties
    // the range, while its members (all Greek lowercase letters here) still match.
    for flags in ["i", "iu"] {
        let regex = Regex::with_flags(r"^[\u0391-\u03ce]+$", RegExpFlags::parse(flags).unwrap()).unwrap();
        assert!(
            regex
                .find_from("αβγδεζηθικλμνξοπρςστυφχψω", 0)
                .next()
                .is_some(),
            "{flags}"
        );
        let ascii = Regex::with_flags(r"^[a-z]+$", RegExpFlags::parse(flags).unwrap()).unwrap();
        assert!(ascii.find_from("QUENCH", 0).next().is_some(), "{flags}");
    }
}

#[test]
fn sticky_matches_only_at_the_start_position() {
    let regex = Regex::with_flags(r"y|\d+", RegExpFlags::default()).unwrap();
    let subject = super::Subject::from_ascii("ab12y".into(), 0.."ab12y".len());
    assert!(regex.find_sticky_in_subject(&subject, 0).next().is_none());
    let digits = regex.find_sticky_in_subject(&subject, 2).next().unwrap();
    assert_eq!(digits.range, 2..4);
    assert_eq!(
        regex
            .find_sticky_in_subject(&subject, 4)
            .next()
            .unwrap()
            .range,
        4..5
    );
    assert!(regex.find_sticky_in_subject(&subject, 6).next().is_none());
}

#[test]
fn latin1_subject_matches_like_its_widened_units() {
    let bytes: std::rc::Rc<[u8]> = std::rc::Rc::from(&b"caf\xe9 \xff\x80x\xe9 caf\xe9"[..]);
    let widened: std::rc::Rc<[u16]> = bytes
        .iter()
        .map(|byte| u16::from(*byte))
        .collect::<Vec<_>>()
        .into();
    let latin1 = super::Subject::latin1(std::rc::Rc::clone(&bytes), 0..bytes.len());
    let wide = super::Subject::new(widened);
    for flags in ["", "u"] {
        for pattern in [
            r"\xe9",
            r"caf.",
            r"[\x80-\xff]+",
            r"\W",
            r"(caf)\xe9\s(caf)",
            r"x\xe9$",
            // The literal lies only after a Latin-1 byte, and then absent, then past Latin-1.
            r"\x80x\xe9",
            r"\xffq",
            r"\u0100",
        ] {
            let regex = Regex::with_flags(pattern, RegExpFlags::parse(flags).unwrap()).unwrap();
            for start in 0..=bytes.len() {
                let found = |subject: &super::Subject| {
                    regex
                        .find_in_subject(subject, start)
                        .next()
                        .map(|found| (found.range, found.captures))
                };
                assert_eq!(found(&latin1), found(&wide), "/{pattern}/{flags} from {start}");
            }
        }
    }
}

#[test]
fn captures_partition_a_greedy_run() {
    let regex = Regex::with_flags("(b+)(b+)(b+)", RegExpFlags::default()).unwrap();
    let matched = regex.find_from("abbbbbbbc", 0).next().unwrap();
    assert_eq!(matched.range, 1..8);
    assert_eq!(matched.captures, vec![Some(1..6), Some(6..7), Some(7..8)]);
}

#[test]
fn automata_backend_preserves_ascii_capture_ranges() {
    let regex = Regex::with_flags("(ab+)", RegExpFlags::default()).unwrap();
    let matched = regex.find_from("zzabbb", 0).next().unwrap();
    assert_eq!(matched.range, 2..6);
    assert_eq!(matched.captures, vec![Some(2..6)]);
}

#[test]
fn unicode_string_class_matches() {
    for (pattern, input) in [("[[0-9]&&\\q{0|2|4|9️⃣}]", "0"), ("[\\q{0|2|4|9️⃣}]", "9️⃣")]
    {
        let regex = Regex::with_flags(pattern, RegExpFlags::parse("v").unwrap()).unwrap();
        assert!(
            regex.find_from(input, 0).next().is_some(),
            "{pattern} {input}"
        );
    }
}
#[test]
fn lookbehind_sticky_prefix() {
    let regex = Regex::with_flags("(?<=^(\\w+))def", RegExpFlags::parse("g").unwrap()).unwrap();
    let input = "abcdefdef".encode_utf16().collect::<Vec<_>>();
    assert!(regex.find_from_utf16(&input, 0).next().is_some());
}

#[test]
fn empty_match_search_past_input_end_terminates() {
    let regex = Regex::with_flags("(?:)", RegExpFlags::default()).unwrap();
    let input = "A😀B".encode_utf16().collect::<Vec<_>>();
    assert!(regex
        .find_from_utf16(&input, input.len() + 1)
        .next()
        .is_none());
    assert!(regex.find_from("A😀B", "A😀B".len() + 1).next().is_none());
}
#[test]
fn lookahead_capture_preserves_extent() {
    let regex = Regex::with_flags("(?:(?=(abc)))a", RegExpFlags::default()).unwrap();
    let matched = regex.find_from("abc", 0).next().unwrap();
    assert_eq!(matched.range, 0..1);
    assert_eq!(matched.captures, vec![Some(0..3)]);
}
#[test]
fn duplicate_group_properties_pattern_matches() {
    let regex = Regex::with_flags(
        "(?:(?<x>a)|(?<y>a)(?<x>b))(?:(?<z>c)|(?<z>d))",
        RegExpFlags::default(),
    )
    .unwrap();
    assert!(regex.find_from("abc", 0).next().is_some());
}

#[test]
fn subjects_shorter_than_every_match_fail_and_longer_ones_still_match() {
    // The minimum length gates every search path: ASCII and wide subjects, sticky and
    // ranged searches, with case folding, optional tails, and empty-matching parts.
    let find = find_both;
    let route = r"^(?:\/users\/profile)(?:\/$)?$";
    assert_eq!(find(route, "i", "/", 0), (None, None));
    assert_eq!(
        find(route, "i", "/USERS/profile", 0),
        (Some(0..14), Some(0..14))
    );
    assert_eq!(
        find(route, "i", "/users/profile/", 0),
        (Some(0..15), Some(0..15))
    );
    assert_eq!(find("a{3}", "", "xaa", 0), (None, None));
    assert_eq!(find("a{3}", "", "xaaa", 1), (Some(1..4), Some(1..4)));
    assert_eq!(find("ab|c", "", "xc", 1), (Some(1..2), Some(1..2)));
    // Zero-width parts consume nothing, so an empty remainder still matches.
    assert_eq!(find("(?=)", "", "ab", 2), (Some(2..2), Some(2..2)));
    assert_eq!(find(r"(a?)\1$", "", "", 0), (Some(0..0), Some(0..0)));
    assert_eq!(find(r"[\q{}]", "v", "", 0), (Some(0..0), Some(0..0)));
    // One astral code point is two units of the subject.
    assert_eq!(
        find("\u{1F600}", "u", "x\u{1F600}", 1),
        (Some(1..3), Some(1..3))
    );
    assert_eq!(find(".", "u", "\u{1F600}", 0), (Some(0..2), Some(0..2)));
}

/// The first match of `pattern` in `text` from `start` by a search and its sticky search, which
/// must agree on the same range.
fn find_both(
    pattern: &str,
    flags: &str,
    text: &str,
    start: usize,
) -> (
    Option<std::ops::Range<usize>>,
    Option<std::ops::Range<usize>>,
) {
    let regex = Regex::with_flags(pattern, RegExpFlags::parse(flags).unwrap()).unwrap();
    let units: std::rc::Rc<[u16]> = text.encode_utf16().collect::<Vec<_>>().into();
    let subject = Subject::new(units);
    let found = regex
        .find_in_subject(&subject, start)
        .next()
        .map(|m| m.range);
    let sticky = regex
        .find_sticky_in_subject(&subject, start)
        .next()
        .map(|m| m.range);
    let range = regex.find_range_in_subject(&subject, start, false);
    assert_eq!(found, range, "{pattern} on {text:?}");
    (found, sticky)
}

#[test]
fn capture_names_follow_source_order_through_quantified_groups() {
    let regex = Regex::with_flags(
        r"(?:(?<first>a)(b))+(?=(?<second>c))(?<last>c)?",
        RegExpFlags::parse("").unwrap(),
    )
    .unwrap();
    assert_eq!(regex.names_for_match(), ["first", "", "second", "last"]);
}

#[test]
fn identifier_names_borrow_plain_text_and_decode_only_valid_escapes() {
    use super::identifier_name;
    use std::borrow::Cow;
    assert!(matches!(identifier_name("π"), Some(Cow::Borrowed("π"))));
    for name in [r"a\uD83D\uDE00b", r"a\u{1f600}b"] {
        assert_eq!(identifier_name(name).as_deref(), Some("a😀b"));
    }
    assert_eq!(identifier_name(r"\u0061π\u{62}").as_deref(), Some("aπb"));
    for bad in [r"\u", r"\u{}", r"\u+123", r"\u{+41}", r"\u000π", r"\uD800", r"\u{110000}", r"\x41"] {
        assert_eq!(identifier_name(bad), None);
    }
}
