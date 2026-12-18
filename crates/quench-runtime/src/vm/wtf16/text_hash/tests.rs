#[test]
fn host_key_preserves_units_and_hash_in_every_byte_lane() {
    for prefix in 0..=2 * super::ASCII_BYTES_PER_WORD {
        for suffix in 0..super::ASCII_BYTES_PER_WORD {
            for middle in ["", "\0", "\u{7f}", "\u{80}", "é", "λ", "😀"] {
                let text = format!("{}{}{}", "a".repeat(prefix), middle, "z".repeat(suffix));
                let wide: Vec<_> = text.encode_utf16().collect();
                super::HashedUnits::with_text(&text, |key| {
                    assert!(key.units() == super::Units::Wide(&wide));
                    assert_eq!(key.hash(), super::Units::Wide(&wide).text_hash());
                    assert_eq!(matches!(key.units(), super::Units::Ascii(_)), text.is_ascii());
                });
            }
        }
    }
}

/// ASCII text hashes as its UTF-16 units and its inline form do, at every inline length.
#[test]
fn ascii_and_wide_hashes_agree() {
    let text = "abcdefghijklmnopqrstuv";
    for len in 0..=text.len() {
        let ascii = &text.as_bytes()[..len];
        let wide: Vec<u16> = ascii.iter().map(|&byte| u16::from(byte)).collect();
        assert_eq!(
            super::Units::Ascii(ascii).text_hash(),
            super::Units::Wide(&wide).text_hash()
        );
        assert_eq!(
            super::str_text_hash(&text[..len]),
            super::Units::Ascii(ascii).text_hash()
        );
        let inline = super::JsString::from_text(&text[..len]);
        assert_eq!(
            inline.inline_text_hash(),
            Some(super::Units::Ascii(ascii).text_hash())
        );
    }
    let wide = "ключ-значение";
    let units: Vec<u16> = wide.encode_utf16().collect();
    assert_eq!(
        super::str_text_hash(wide),
        super::Units::Wide(&units).text_hash()
    );
}

/// Strings agree with their UTF-16 units across word edges, including split surrogate pairs.
#[test]
fn text_hash_agrees_across_utf16_word_boundaries() {
    for text in [
        "\0",
        "é",
        "Ā",
        "😀",
        "abc😀x",
        "abcd😀x",
        "abcdefg😀x",
        "abcdefgh😀x",
        "abcdefghijkl😀x",
        "a longer non-ASCII string with a split 😀 and \0",
    ] {
        let units: Vec<u16> = text.encode_utf16().collect();
        let expected = super::str_text_hash(text);
        assert_eq!(expected, super::Units::Wide(&units).text_hash(), "{text:?}");

        let bytes = units.iter().copied().map(u8::try_from).collect::<Result<Vec<_>, _>>();
        if let Ok(latin1) = bytes {
            assert_eq!(
                expected,
                super::Units::Latin1(&latin1).text_hash(),
                "{text:?}"
            );
        }
    }
}
