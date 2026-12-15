//! Backtracking matcher tests: text forms.

use super::*;

#[test]
fn matches_classes_of_strings() {
    // (pattern, subject, expected match in UTF-8 offsets), checked against V8's results.
    let cases: &[(&str, &str, Option<(usize, usize)>)] = &[
        (r"[\q{abc|ab|a}]c?", "abc", Some((0, 3))),
        (r"[\q{abc|ab|a}]c?", "abd", Some((0, 2))),
        (r"[\q{abc|ab|a}]+?b", "ab", Some((0, 2))),
        (r"[\q{abc|ab|a}]+b", "abcab", Some((0, 5))),
        (r"(?<=[\q{ab|b}])c", "xabc", Some((3, 4))),
        (r"(?<=[\q{ab|b}])c", "xc", None),
        (r"(?<=(?:^|x)[\q{ab|b}])c", "xabc", Some((3, 4))),
        (r"(?<![\q{ab}])c", "abc ac", Some((5, 6))),
        (
            r"\p{RGI_Emoji_Flag_Sequence}x",
            "\u{1F1EB}\u{1F1F7}x",
            Some((0, 9)),
        ),
        (r"[[\q{bc}a]&&\q{bc}]", "abc", Some((1, 3))),
    ];
    for &(pattern, subject, expected) in cases {
        let regex = Regex::with_flags(pattern, RegExpFlags::parse("v").unwrap()).unwrap();
        let found = regex
            .find_from(subject, 0)
            .next()
            .map(|found| (found.range.start, found.range.end));
        assert_eq!(found, expected, "/{pattern}/v on {subject:?}");
    }
}

#[test]
fn matches_the_recorded_answers() {
    golden_check();
}

#[test]
/// One search's answer on every form of a subject: decoded units, code units, ASCII bytes,
/// and sticky searches at the match's start.
fn matches_on_every_text_form() {
    for flags in ["", "i", "m", "s", "u", "im", "iu", "v", "iv"] {
        for &pattern in PATTERNS {
            let Ok(regex) = Regex::with_flags(pattern, RegExpFlags::parse(flags).unwrap()) else {
                continue;
            };
            for &subject in SUBJECTS {
                let units =
                    units_from_str(subject, regex.flags.contains(RegExpFlags::UNICODE) || regex.flags.contains(RegExpFlags::UNICODE_SETS));
                for first in 0..=units.len() {
                    check_text_forms(
                        &regex,
                        subject,
                        &units,
                        first,
                        &format!("/{pattern}/{flags} on {subject:?} from {first}"),
                    );
                }
            }
        }
    }
}
