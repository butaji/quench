use super::*;

#[test]
fn family_group_keys_collapse_javascript_and_separate_variants() {
    let javascript = Family::javascript().group();
    let single_module = Family::heap(library::FIELD_ROW).group();
    assert_eq!(javascript, single_module);

    let other = [Family::Fixed, Family::Wasm, Family::Regexp, Family::Call];
    for (i, family) in other.iter().enumerate() {
        assert_ne!(javascript, family.group());
        for different in &other[i + 1..] {
            assert_ne!(family.group(), different.group());
        }
    }
}

#[test]
fn fusion_and_packing_require_the_same_sources() {
    let code = library::library()[0];
    let numeric = Family::number(code.0);
    let number = Node::Number(code);
    use library::{FIELD_ROW, MEM, STAGED_FIRST, INDEX_ROW};
    let element = Node::Heap((INDEX_ROW, false, MEM, MEM, MEM));
    let arrays = Family::heap(INDEX_ROW);
    let heap = Node::Heap((FIELD_ROW, false, MEM, MEM, MEM));
    let staged = Node::Heap((STAGED_FIRST, false, MEM, MEM, MEM));
    let read = Node::Heap((library::IC_GET_PACKED_ROW, true, MEM, MEM, MEM));
    let store = Node::Heap((library::IC_SET_INT_ROW, false, MEM, MEM, MEM));
    let cache = Family::heap(library::IC_GET_ROW).join(Family::heap(library::IC_SET_ROW));
    let fields = Family::heap(FIELD_ROW);
    let values = Family::heap(STAGED_FIRST);
    for (pair, required) in [
        ([number, number], numeric),
        ([read, store], cache),
        ([store, read], cache),
        ([number, heap], numeric.join(fields)),
        ([heap, number], numeric.join(fields)),
        ([heap, heap], fields),
        ([element, heap], arrays.join(fields)),
        ([number, element], numeric.join(arrays)),
        ([staged, staged], values),
        ([heap, staged], fields.join(values)),
        ([staged, number], numeric.join(values)),
    ] {
        let fused = Row::Sequence(pair).bind();
        assert_eq!(fused.needs.family, required);
        let rows = pair.map(|node| Row::Step(node).bind());
        let parts = shard_parts(&rows);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].needs.family, Family::Fixed);
        assert_eq!(parts[1].needs, fused.needs);
    }
}

fn expected_order<T>(original: T, flipped: T, a: u8, b: u8) -> T {
    use library::*;
    match (a, b) {
        (PIN..=LAST_INT_PIN, PIN..=LAST_INT_PIN) if a != b => original,
        (PIN.., PIN..) => flipped,
        _ => original,
    }
}

fn expected_heap_value(code: library::HeapCode) -> library::HeapCode {
    use library::*;
    let (kind, entry, dst, a, b) = code;
    match (kind, dst, a, b) {
        (EMPTY_ARRAY_ROW | EMPTY_OBJECT_ROW | EMPTY_ONE_BASED_ARRAY_ROW, MEMINT | PIN.., _, _) =>
            (EMPTY_OBJECT_ROW, entry, MEMINT, a, b),
        (_, _, MEM | CONST, _) => code,
        (STAGED_COERCIBLE, _, MEMINT | IMM | PIN..=LAST_INT_PIN, _) => (kind, entry, dst, PIN, b),
        (_, _, _, MEM | CONST) => code,
        (STAGED_LOOSE_EQ | STAGED_STRICT_EQ | STAGED_VALUE_EQ, ..) => (STAGED_RELVAL_EQ, entry, dst, a, b),
        (STAGED_LOOSE_NE | STAGED_STRICT_NE | STAGED_VALUE_NE, ..) => (STAGED_RELVAL_NE, entry, dst, a, b),
        (STAGED_RELVAL_GT, ..) => expected_order(code, (STAGED_RELVAL_LT, entry, dst, b, a), a, b),
        (STAGED_RELVAL_GE, ..) => expected_order(code, (STAGED_RELVAL_LE, entry, dst, b, a), a, b),
        _ => code,
    }
}

#[test]
fn heap_residuals_are_closed_and_idempotent() {
    use library::*;
    use std::collections::BTreeSet;
    use typed_array_catalog::TypedArrayKind as K;
    let catalog: BTreeSet<_> = heap_library().into_iter().collect();
    let mut aliases = BTreeSet::new();
    for &code @ (kind, entry, dst, a, b) in &catalog {
        let target = heap_residual(code);
        assert!(catalog.contains(&target));
        assert_eq!(heap_residual(target), target);
        if entry {
            assert_eq!(target, (target.0, entry, dst, a, b));
            if target != code {
                aliases.insert((kind, target.0));
            }
            continue;
        }
        assert_eq!(target, expected_heap_value(code));
    }
    let load = |k: K| TYPED_INDEX_ROW + k as u8;
    let store = |k: K| TYPED_STORE_ROW + k as u8;
    assert_eq!(aliases, BTreeSet::from([
        (load(K::Uint8Clamped), load(K::Uint8)),
        (store(K::Int8), store(K::Uint8)),
        (store(K::Int16), store(K::Uint16)),
        (store(K::Int32), store(K::Uint32)),
    ]));
}

#[test]
fn guaranteed_exit_rows_alias_only_single_steps() {
    use library::*;
    let catalog = heap_library();
    let mut aliases = Aliases::default();
    let mut emitted = String::new();
    let mut qualifying = std::collections::BTreeSet::new();
    for &(kind, entry, dst, a, b) in &catalog {
        let code = (kind, entry, dst, a, b);
        let expected_exit = match code {
            (STORE_ROW, true, ..) => true,
            (STAGED_REMAINDER, false, _, a, b) => a >= PINF || b >= PINF,
            _ => false,
        };
        assert_eq!(guaranteed_exit(code), expected_exit);
        if expected_exit {
            qualifying.insert(supernode_rules::name(&[Node::Heap(code)]));
        }
        aliases.stencil(&mut emitted, &[Node::Heap(code)]);
    }
    assert!(!qualifying.is_empty());
    assert_eq!(
        aliases.names["exit_here"]
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>(),
        qualifying
    );

    let fused = [
        Node::Heap((STORE_ROW, true, MEM, 1, 2)),
        Node::Heap((STAGED_REMAINDER, false, MEM, PINF, MEM)),
    ];
    let mut source = String::new();
    let mut fused_aliases = Aliases::default();
    fused_aliases.stencil(&mut source, &fused);
    assert!(source.contains("store_row::<true, 1, 2>"));
    assert!(source.contains(&format!("staged_rows::run::<{STAGED_REMAINDER}, 0, {PINF}, {MEM}>")));
    assert!(fused_aliases.names.is_empty());

    for code in [
        (STORE_ROW, false, MEM, 1, 2),
        (TYPED_STORE_ROW, true, MEM, 1, 2),
        (STAGED_REMAINDER, false, MEM, PIN, MEM),
    ] {
        assert!(!guaranteed_exit(code));
    }
}

#[test]
fn number_residuals_are_closed_and_idempotent() {
    use library::*;
    let catalog: std::collections::BTreeSet<_> = library().into_iter().collect();
    for &code in &catalog {
        let target = number_residual(code);
        assert!(catalog.contains(&target));
        assert_eq!(number_residual(target), target);
        assert_eq!(Family::number(code.0), Family::number(target.0));
        assert_eq!(target, same_register(code).unwrap_or_else(|| expected_number(code)));
    }
    assert_eq!(
        number_residual((library::EXACT_NEG, library::MEM, library::MEM, library::MEM, true)),
        (library::EXACT_NEG, library::MEM, library::MEM, library::MEM, true)
    );
}

fn expected_number(code: library::Code) -> library::Code {
    use library::*;
    let (kind, dst, a, b, spec) = code;
    match (kind, a, b) {
        (COPY, _, _) => (MOVE, dst, a, b, spec),
        (CEIL | TRUNC, MEMINT | IMM | PIN..=LAST_INT_PIN, _) => (FLOOR, dst, a, b, spec),
        (NULLISH_EQ..=NOT_NF, _, _) if a != MEM => (kind, dst, PIN, b, spec),
        (BIT_TEST, PINF.., PIN..=LAST_INT_PIN) => (kind, dst, b, a, spec),
        (LT..=NE, _, _) => expected_relation(code),
        (EXACT_ADD..=EXACT_MUL, _, _)
            if !spec
                && (any_double(dst, a, b)
                    || matches!(a, MEM | CONST)
                    || matches!(b, MEM | CONST)) =>
        {
            code
        }
        (EXACT_ADD..=EXACT_MUL, _, _) => (ADD + (kind - EXACT_ADD), dst, a, b, true),
        _ if is_bitwise(kind) => (kind, dst, a, b, true),
        _ => code,
    }
}

fn expected_relation((kind, dst, a, b, spec): library::Code) -> library::Code {
    use library::*;
    let int = |p| matches!(p, MEMINT | IMM | PIN..=LAST_INT_PIN);
    let bound = spec || (int(a) && int(b));
    let direct = (kind, dst, a, b, bound);
    match kind {
        GT => expected_order(direct, (LT, dst, b, a, bound), a, b),
        GE => expected_order(direct, (LE, dst, b, a, bound), a, b),
        _ => direct,
    }
}

fn same_register((kind, dst, a, b, _): library::Code) -> Option<library::Code> {
    use library::*;
    if a != b {
        return None;
    }
    match (kind, a) {
        (EXACT_SUB | SUB | SUB_NO_OVERFLOW, PIN..=LAST_INT_PIN) =>
            Some((SUB, dst, PIN, PIN, dst < PINF)),
        (XOR, PIN..=LAST_INT_PIN) => Some((XOR, dst, PIN, PIN, true)),
        (OR, PIN..) => Some((AND, dst, a, a, true)),
        (MAX, PINF..) => Some((MIN, dst, a, a, true)),
        _ => None,
    }
}

#[test]
fn heap_layout_distinguishes_fused_and_standalone_steps() {
    use library::*;
    let target = StencilTarget::Elf(Arch::X86_64);
    let number = Node::Number(library()[0]);
    let heap = |kind| Node::Heap((kind, false, MEM, MEM, MEM));
    let layout = |rows: &[Instance]| UnitLayout::of(target, &shard_parts(rows)[1]);
    assert_eq!(layout(&[Row::Step(number).bind()]), UnitLayout::Numeric);
    for kind in [INDEX_ROW, STORE_ROW, FIELD_ROW, IC_GET_ROW, STAGED_FIRST] {
        let pair = [number, heap(kind)];
        let separate = pair.map(|node| Row::Step(node).bind());
        assert_eq!(layout(&separate), UnitLayout::Mixed);
        assert_eq!(layout(&[Row::Sequence(pair).bind()]), UnitLayout::Numeric);
        let expected = match kind {
            INDEX_ROW | STORE_ROW => UnitLayout::Indexed(Arch::X86_64),
            _ => UnitLayout::Heap,
        };
        assert_eq!(layout(&separate[1..]), expected);
    }
}

#[test]
fn arm_preserves_indexed_concurrency_without_splitting_units() {
    use library::*;
    let rows = [TYPED_INDEX_ROW, TYPED_STORE_ROW, FIELD_ROW]
        .map(|kind| Row::Step(Node::Heap((kind, false, MEM, MEM, MEM))).bind());
    for target in [StencilTarget::MachOArm64, StencilTarget::Elf(Arch::Aarch64)] {
        let indexed = UnitLayout::of(target, &shard_parts(&rows[..2])[1]);
        assert_eq!(indexed.limit(), None);
        assert_eq!(indexed.backend(1), Some("--jobs-backend=3"));
        assert_eq!(indexed.backend(shards::MAX_WORKERS), Some("--jobs-backend=2"));
        assert_eq!(UnitLayout::of(target, &shard_parts(&rows)[1]), UnitLayout::Original);
    }
}

#[test]
fn mixed_units_keep_dense_steps_together_with_numeric_context() {
    use library::{INDEX_ROW, STORE_ROW};
    let catalog = all_instances(&[], Arch::X86_64);
    let target = StencilTarget::Elf(Arch::X86_64);
    let mut dense_units = 0;
    for part in shard_parts(&catalog) {
        let layout = UnitLayout::of(target, &part);
        if layout != UnitLayout::Mixed {
            continue;
        }
        for unit in part.body.into_iter().flat_map(|members| layout.units(members)) {
            let dense = |row: &Instance| matches!(
                row.body, Row::Step(Node::Heap((INDEX_ROW | STORE_ROW, ..)))
            );
            if unit.iter().any(dense) {
                dense_units += 1;
                assert!(unit.iter().any(|row| matches!(row.body, Row::Step(Node::Number(_)))));
            }
        }
    }
    assert_eq!(dense_units, 1);
}

#[test]
fn alias_names_share_the_checked_body_and_keep_their_counts() {
    let mut aliases = Aliases::default();
    aliases.insert("b".into(), "c".into());
    let one = aliases.digest();
    aliases.insert("b".into(), "a".into());
    assert_ne!(aliases.digest(), one);
    let body = TableRow { code: vec![0x50], hot_len: 1, relocs: Vec::new() };
    let mut counts = Counts::default();
    body.count(&mut counts, 1);
    let built = [(vec![("b".into(), body)], counts)];
    let (rows, total) = aliases.expand(&built, Arch::X86_64);
    assert_eq!(rows.iter().map(|pair| pair.0).collect::<Vec<_>>(), ["a", "b", "c"]);
    assert!(rows.iter().all(|pair| std::ptr::eq(pair.1, rows[0].1)));
    assert_eq!(total.framed, 3);
    assert_eq!(total.unchained, 0);
}
