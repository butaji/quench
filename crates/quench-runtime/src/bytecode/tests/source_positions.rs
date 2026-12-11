//! Bytecode tests: source positions.

use super::*;

#[test]
fn fused_field_source_locations_survive_binary_round_trip_and_validate_coordinates() {
    // The stable Node oracle reports columns 87 and 89 for these two distinct gets.
    let source = "const positions=[];Error.prepareStackTrace=(_,frames)=>frames.find(site=>site.getFunctionName()==='read').getColumnNumber();\nconst leaf={get b(){positions.push(new Error().stack);return 1}};\nclass Holder{get a(){positions.push(new Error().stack);return leaf}read(){return this.a.b}}\nnew Holder().read();if(JSON.stringify(positions)!=='[87,89]')throw Error('lost field source locations');";
    for generic in [false, true] {
        let program = if generic {
            crate::Engine::specialize_unspecialized(source, "fused-field-binary.js")
        } else {
            crate::Engine::specialize(source, "fused-field-binary.js")
        }
        .unwrap();
        let path = std::env::temp_dir().join(format!(
            "quench-fused-source-{}-{generic}",
            std::process::id()
        ));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        crate::Runtime::new(crate::SystemHost)
            .execute(&decoded)
            .unwrap();
        let site = program
            .field_sites
            .iter()
            .position(|site| site.second.is_some())
            .expect("nested field site");
        {
            let offset = u32::MAX - 1;
            let mut invalid = program.clone();
            invalid.field_sites[site].sources[0] = offset;
            invalid.write_binary(&path).unwrap();
            assert!(
                ResidualProgram::read_binary(&path)
                    .unwrap_err()
                    .contains("invalid field site")
            );
        }
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn source_lines_share_javascript_boundaries_and_preserve_wrapper_origins() {
    let text = "a\r\nb\rc\nd\u{2028}e\u{2029}";
    assert_eq!(
        super::super::source_line_starts(text).collect::<Vec<_>>(),
        [0, 3, 5, 7, 11, 15]
    );
    let source = super::super::ProgramSource {
        text: super::super::SourceText::Shared(text.into()),
        typescript: false,
        base: 0,
        line_offset: 0,
        column_offset: 0,
        call_sites: Default::default(),
        layout: Default::default(),
    };
    for (index, expected) in ["a", "b", "c", "d", "e", ""].into_iter().enumerate() {
        assert_eq!(source.source_line(index as u32 + 1), Some(expected));
    }
    assert_eq!(source.source_line(7), None);
    assert_eq!(source.source_line(0), None);
    assert_wrapper_origins();
}

/// A wrapped source and a static body kept without its wrapper prefix keep their line origins.
fn assert_wrapper_origins() {
    let wrapped = wrapped_source();
    assert_eq!(wrapped.source_line(1), Some("first"));
    assert_eq!(wrapped.source_line(2), Some("second"));
    assert_eq!(wrapped.source_line(3), Some("third"));
    // A static body kept without its wrapper prefix starts at the wrapper origin.
    let prefix = "(function () {\n  ";
    let body = "first\nsecond";
    let (line_offset, column_offset) = crate::wrapper_origin(prefix).unwrap();
    let retained = super::super::ProgramSource {
        text: super::super::SourceText::Static(body),
        typescript: false,
        base: prefix.len() as u32,
        line_offset,
        column_offset,
        call_sites: Default::default(),
        layout: Default::default(),
    };
    assert_eq!(retained.source_line(1), Some("first"));
    assert_eq!(retained.source_line(2), Some("second"));
    let second = (prefix.len() + body.find("second").unwrap()) as u32;
    assert_eq!(retained.slice(second, second + 6), Some("second"));
    assert_eq!(retained.slice(0, second), None);
}

/// A source of three lines, the first of them wrapped by a wrapper prefix.
fn wrapped_source() -> super::super::ProgramSource {
    super::super::ProgramSource {
        text: super::super::SourceText::Shared("wrapper\r\n😀first\rsecond\u{2028}third".into()),
        typescript: false,
        base: 0,
        line_offset: 1,
        column_offset: 2,
        call_sites: Default::default(),
        layout: Default::default(),
    }
}

#[test]
fn source_layout_maps_offsets_to_utf16_lines_and_columns() {
    // LF, an astral character (two UTF-16 units, four UTF-8 bytes) and CRLF.
    let text = "ab\n\u{1F600}c\r\nd";
    let layout = SourceLayout::of(text);
    let expected = [
        (0, (1, 1)),
        (1, (1, 2)),
        (2, (1, 3)),
        (3, (2, 1)),
        (7, (2, 3)),
        (8, (2, 4)),
        (9, (2, 5)),
        (10, (3, 1)),
        (11, (3, 2)),
    ];
    for (offset, (line, column)) in expected {
        assert_eq!(
            layout.line_column(offset),
            SourcePosition { line, column },
            "offset {offset}"
        );
    }
}

#[test]
fn source_positions_round_trip_every_delta_shape() {
    let positions = [
        SourceOffset { pc: 0, offset: 40 },
        SourceOffset { pc: 1, offset: 7 },
        SourceOffset {
            pc: 9,
            offset: 200_000,
        },
        SourceOffset {
            pc: 300,
            offset: 200_001,
        },
        SourceOffset {
            pc: u32::MAX,
            offset: u32::MAX,
        },
    ];
    let table = positions.into_iter().collect::<SourcePositions>();
    assert_eq!(table.iter().collect::<Vec<_>>(), positions);
    assert_eq!(table.last(), positions.last().copied());
    assert_eq!(table.at(8), Some(positions[1].offset));
    assert_eq!(table.at(300), Some(positions[3].offset));
}
