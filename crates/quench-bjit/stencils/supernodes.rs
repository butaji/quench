//! The supernode library the planner reads: the rules (`supernode_rules.rs`) and the list
//! `build.rs` generated from `crates/quench-bjit/supernodes.txt` (`build/supernodes.rs`). The
//! generated file, which `QUENCH_SUPERNODES` names, holds `FAMILIES` (the opcodes the list's labels
//! may name, with their row family) and `SUPERNODES` (the entries, each with its miner pattern text,
//! feeds, place sets and evidence). `build.rs` itself includes `supernode_rules.rs` alone, since the
//! list does not exist until it has run.

/// The rules read the library through their parent (`supernode_rules.rs`, `use super::library`).
use super::library;
pub use library::{Code, HeapCode};
#[path = "supernode_rules.rs"]
mod rules;
pub use rules::*;

// Check names where the generated table is compiled. Edits to the opcode
// catalog then invalidate this library alone, leaving both generators fresh.
macro_rules! representative {
    ($($tokens:tt)*) => {};
}
macro_rules! opcodes {
    ($d:tt; $($name:ident $(; $column:ident $($value:ident)+)+, @ $result:ident, @ fields $fields:tt),+ $(,)?) => {
        macro_rules! opcode {
            $(($name) => { stringify!($name) };)+
            ($d unknown:ident) => {
                compile_error!(concat!("supernodes.txt: unknown opcode ", stringify!($d unknown)))
            };
        }
    };
}
#[macro_use]
#[allow(unused_imports)]
#[path = "../../quench-runtime/src/bytecode/opcode_rows.rs"]
mod opcode_rows;

macro_rules! family {
    ($name:ident, $row:ident, $kind:ident) => {{
        let _ = opcode!($row);
        (opcode!($name), Family::$kind)
    }};
}

// A listed supernode must project to a pair the engine installs.
macro_rules! fused_pairs {
    ($d:tt; $(($a:ident, $b:ident)),+ $(,)?) => {
        macro_rules! fused {
            $(($a, $b, $d node:expr) => { $d node };)+
            ($d first:ident, $d second:ident, $d node:expr) => {
                compile_error!(concat!("supernodes.txt: no fused pair for ",
                    stringify!($d first), " and ", stringify!($d second)))
            };
        }
    };
}
#[macro_use]
#[path = "../../quench-runtime/src/staged/fused_pairs.rs"]
mod fused_pairs;

include!(env!("QUENCH_SUPERNODES"));

#[cfg(test)]
pub fn listed_variants() -> std::collections::BTreeSet<[Node; NODES]> {
    SUPERNODES
        .iter()
        .flat_map(|entry| variants(entry, &parse(entry.pattern, FAMILIES).expect(entry.pattern)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::numeric::library::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_checked_in_list_parses_and_fits_its_budgets() {
        assert!(SUPERNODES.len() <= MAX_SUPERNODES);
        for (index, supernode) in SUPERNODES.iter().enumerate() {
            let shape = parse(supernode.pattern, FAMILIES).expect(supernode.pattern);
            assert!(candidates(shape).contains(&index));
            assert!(matches!(shape[1], Key::Number(_)), "{}", supernode.pattern);
            assert!(!supernode.feeds.is_empty() && !supernode.evidence.is_empty());
        }
        assert!(
            listed_variants().len() <= MAX_VARIANTS,
            "{}",
            listed_variants().len()
        );
    }

    #[test]
    fn the_counted_loop_rows_are_listed_families() {
        for expected in ["CountedLoopPrep", "CountedLoopStep"] {
            assert!(FAMILIES.iter().any(|(opcode, _)| *opcode == expected), "{expected}");
        }
    }

    #[test]
    fn miner_patterns_parse_to_keys_and_links() {
        let shape = parse("Binary(>>) ; Binary(&) [0>1]", FAMILIES).unwrap();
        assert_eq!(shape, [Key::Number(SHR), Key::Number(AND)]);
        assert_eq!(
            parse("GetIndex ; NumericAdd(+) [0>1]", FAMILIES).unwrap()[0],
            Key::Heap(INDEX_ROW)
        );
        assert_eq!(
            parse("Binary(<<) ; JumpBinaryFalse(>=) [0>1]", FAMILIES).unwrap()[1],
            Key::Number(GE)
        );
    }

    #[test]
    fn comparison_aliases_select_the_same_rows() {
        for (op, alias, kind) in [("==", "===", EQ), ("!=", "!==", NE)] {
            for symbol in [op, alias] {
                let pattern = format!("GetIndex ; JumpBinaryFalse({symbol}) [0>1]");
                assert_eq!(parse(&pattern, FAMILIES).unwrap()[1], Key::Number(kind));
            }
        }
    }

    #[test]
    fn projecting_fused_rows_preserves_shape_and_order() {
        let pattern = "GetIndex ; NumericAdd(+) [0>1]";
        let (shape, rows) = rules::parse_with(pattern, |opcode| match opcode {
            "GetIndex" => Some((Family::Index, "GetIndex")),
            "NumericAdd" => Some((Family::Value, "Binary")),
            _ => None,
        })
        .unwrap();
        assert_eq!(Some(shape), parse(pattern, FAMILIES));
        assert_eq!(rows, ["GetIndex", "Binary"]);
    }

    #[test]
    fn patterns_the_library_cannot_build_are_refused() {
        for text in [
            "Binary(&) ; Binary(<) [0>1]",
            "JumpBinaryFalse(+) ; Binary(&) [0>1]",
            "Move ; NumericAdd(+) [0>1]",
            "NumericAdd(+) ; NumericAdd(+) []",
            "NumericAdd(+) ; NumericAdd(+) [1>0]",
            "NumericAdd(+) ; NumericAdd(+) ; NumericAdd(+) [0>1,1>2]",
            "NumericAdd(+)",
        ] {
            assert_eq!(parse(text, FAMILIES), None, "{text}");
        }
    }

    #[test]
    fn a_variant_keeps_the_value_between_rows_in_its_own_pin_and_the_hole_roles_apart() {
        let mut names = BTreeSet::new();
        for nodes in listed_variants() {
            let (Node::Number((_, dst, a0, b0, _)) | Node::Heap((_, _, dst, a0, b0))) = nodes[0];
            assert!((PIN..=LAST_INT_PIN).contains(&dst), "{nodes:?}");
            assert_eq!(roles(&nodes[0]) & roles(&nodes[1]), 0, "{nodes:?}");
            let Node::Number((_, second_dst, a, b, _)) = nodes[1] else {
                panic!("{nodes:?}")
            };
            assert!(![a0, b0, second_dst].contains(&dst), "{nodes:?}");
            assert_eq!(
                [a, b].iter().filter(|place| **place == dst).count(),
                1,
                "{nodes:?}"
            );
            assert!(names.insert(super::name(&nodes)), "{nodes:?}");
        }
    }

    #[test]
    fn each_shared_pin_uses_only_its_own_producers() {
        let places = NodePlaces {
            dst: &[PIN, PIN + 1],
            a: &[PIN, PIN + 1],
            b: &[PIN, PIN + 1],
            ..VALUE_FIRST
        };
        let node: Supernode = Supernode {
            feeds: &[Operand::A, Operand::A],
            places: [places, places],
            ..SUPERNODES[0]
        };
        let expected = [(PIN, PIN + 1), (PIN + 1, PIN)].map(|(pin, other)| [
            Node::Number(canonical((MUL, pin, other, other, true))),
            Node::Number(canonical((ADD, other, pin, other, true))),
        ]);
        let shape = [Key::Number(MUL), Key::Number(ADD)];
        assert_eq!(variants(&node, &shape), BTreeSet::from(expected));
    }

    #[test]
    fn roles_name_the_hole_users() {
        assert_eq!(roles(&Node::Number((ADD, PIN, PIN + 1, IMM, true))), 1 << 2);
        assert_eq!(roles(&Node::Number((LT, MEM, PIN, PIN + 1, true))), 0);
        assert_eq!(
            roles(&Node::Heap((INDEX_ROW, false, PIN, MEM, PIN))),
            1 << 1
        );
    }
}
