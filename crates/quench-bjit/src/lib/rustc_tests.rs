use super::{numeric::library, rustc};

/// The routines around a region's rows (`stencils/entry.rs`).
const ROUTINES: [&str; 4] = ["entry_thunk", "entry_resume", "leave_word", "leave_pop"];

/// Every row the library names was built, and canonicalizing is idempotent.
#[test]
fn the_library_is_built() {
    // The base tier's rows are x86-64's only (`build.rs` `instances`).
    #[cfg(target_arch = "x86_64")]
    for code in library::library() {
        assert_eq!(library::canonical(code), code);
        assert!(rustc::stencil(&library::name(code)).is_some(), "{code:?}");
    }
    for name in ROUTINES {
        let stencil = rustc::stencil(name).expect("library routine");
        assert!(matches!(stencil.code, std::borrow::Cow::Borrowed(_)), "{name}");
        let again = rustc::stencil(name).expect("same library routine");
        assert!(std::ptr::eq(stencil.code.as_ref(), again.code.as_ref()));
    }
    #[cfg(target_arch = "x86_64")]
    for code in library::heap_library() {
        assert_eq!(library::heap_canonical(code), code);
        assert!(
            rustc::stencil(&library::heap_name(code)).is_some(),
            "{code:?}"
        );
    }
    for code in crate::wasm::wasm_library() {
        assert!(
            rustc::stencil(&crate::wasm::wasm_name(code)).is_some(),
            "{code:?}"
        );
    }
    #[cfg(target_arch = "x86_64")]
    for name in crate::wasm::ROUTINES {
        assert!(rustc::stencil(name).is_some(), "{name}");
    }
}

/// Every patched field of every stencil lies inside its code, and names a hole the copy
/// patches: the range `copy_patch` writes through.
#[test]
fn patch_ranges_lie_inside_the_code() {
    let mut names: Vec<String> = ROUTINES.map(String::from).into();
    #[cfg(target_arch = "x86_64")]
    names.extend(
        library::library()
            .into_iter()
            .map(library::name)
            .chain(library::heap_library().into_iter().map(library::heap_name)),
    );
    for name in names {
        let stencil = rustc::stencil(&name).unwrap_or_else(|| panic!("{name}"));
        for field in &stencil.imm32 {
            assert!(
                field.offset as usize + 4 <= stencil.code.len()
                    && (field.index as usize) < crate::HOLES,
                "{name}: {field:?}"
            );
        }
        for reloc in &stencil.relocs {
            let width = if reloc.class == crate::ABS64 { 8 } else { 4 };
            assert!(
                reloc.offset as usize + width <= stencil.code.len(),
                "{name}: {reloc:?}"
            );
            assert!(
                crate::class::is_successor(reloc.class) || (reloc.index as usize) < crate::HOLES,
                "{name}: {reloc:?}"
            );
        }
    }
}

/// A layout read patches one offset and a shape read patches both offsets.
/// A prototype read patches a holder shape and
/// one offset. Stores take the wide offset. Chained hits branch past the chain
/// and the last entry exits on a miss.
#[cfg(target_arch = "x86_64")]
#[test]
fn cache_rows_patch_their_entry_holes_and_take_their_successors() {
    use super::numeric::library::{MEM, heap_canonical, heap_name};
    use super::numeric::row_names::{
        HELD_ROW, IC_GET_ARENA_ROW, IC_GET_HOLDER_ROW, IC_GET_PACKED_ROW, IC_GET_ROW,
        IC_KNOWN_GET_FLAT_ROW, IC_SET_ROW, SITE_ROW,
    };
    let row = |heap, chained| {
        let stencil = rustc::stencil(&heap_name(heap_canonical((heap, chained, MEM, MEM, MEM))))
            .expect("a cache row");
        let mut values: Vec<u32> = stencil.imm32.iter().map(|field| field.index).collect();
        values.sort_unstable();
        values.dedup();
        let successors: Vec<u32> = stencil
            .relocs
            .iter()
            .filter(|reloc| crate::class::is_successor(reloc.class))
            .map(|reloc| reloc.index)
            .collect();
        (values, successors)
    };
    // Layout reads patch both frame displacements directly. A shape or
    // holder read uses the last hole for its second slot offset or holder slot.
    for get in [IC_GET_ARENA_ROW, IC_GET_PACKED_ROW] {
        assert_eq!(row(get, true).0, [0, 2, 3, 4]);
    }
    for get in [SITE_ROW, HELD_ROW, IC_KNOWN_GET_FLAT_ROW] {
        assert!(row(get, false).0.contains(&4), "receiver displacement for {get}");
    }
    assert_eq!(row(IC_GET_ROW, false).0, [0, 2, 3, 4]);
    assert_eq!(row(IC_GET_HOLDER_ROW, false).0, [0, 2, 3, 4]);
    // A store's atom (hole 2) is a Stable fact the code holds, which the row does not read.
    assert_eq!(row(IC_SET_ROW, false).0, [0, 1, 3, 4]);
    for heap in [IC_GET_ROW, IC_GET_ARENA_ROW, IC_GET_PACKED_ROW, IC_GET_HOLDER_ROW, IC_SET_ROW] {
        let (last, chained) = (row(heap, false).1, row(heap, true).1);
        assert!(
            last.contains(&crate::EXIT) && !last.contains(&crate::TAKEN),
            "{heap}: {last:?}"
        );
        assert!(
            chained.contains(&crate::TAKEN) && chained.contains(&crate::NEXT),
            "{heap}: {chained:?}"
        );
    }
}

#[test]
fn placement_drops_only_the_jump_to_the_physical_successor() {
    use super::numeric::supernodes::{listed_variants, name};
    use super::{HOLES, NEXT, Row, placement};

    let stencil = listed_variants()
        .into_iter()
        .filter_map(|[first, _]| rustc::stencil(&name(&[first])))
        .find(|row| matches!(row.tail, Some((NEXT, _))))
        .expect("a producer with a fall-through jump");
    let row = |cold| Row {
        stencil: &stencil,
        hole: &[0; HOLES],
        taken: None,
        cold,
    };
    let full = stencil.hot_len;
    let adjacent = stencil.hot_bytes(|edge| edge == NEXT);
    assert!(adjacent < full);
    assert_eq!(placement(&[row(false), row(false)]).1, [0, adjacent]);
    assert_eq!(
        placement(&[row(false), row(true), row(false)]).1,
        [0, full + full, full]
    );
}

/// A 16-byte stencil, hot for its first 8 bytes, with 64-bit holes at offsets 0 and 8.
fn two_word_holes_stencil() -> super::Stencil {
    use super::{Reloc, Stencil, class};

    Stencil {
        code: vec![0; 16].into(),
        hot_len: 8,
        tail: None,
        imm32: vec![],
        relocs: [0, 8]
            .map(|offset| Reloc {
                offset,
                class: class::ABS64,
                index: 0,
                addend: 0,
            })
            .to_vec(),
    }
}

#[test]
fn copying_and_symbol_projection_share_hot_and_cold_offsets() {
    use super::{HOLES, Row, layout};

    let stencil = two_word_holes_stencil();
    let row = |cold, hole| Row {
        stencil: &stencil,
        hole,
        cold,
        taken: None,
    };
    let rows = [row(true, &[1; HOLES]), row(false, &[2; HOLES])];
    let placed = layout(&rows);
    let mut code = vec![0; placed.code_len()];
    // SAFETY: the buffer contains the entire placement and is independent of its inputs.
    unsafe { placed.copy_patch(code.as_mut_ptr(), |_, _| unreachable!()) };
    assert_eq!(code.len(), 32);
    assert_eq!(placed.starts(), [8, 0]);
    let fields = placed.symbolic_fields(|_, _| true);
    assert_eq!(
        fields.iter().map(|f| f.offset).collect::<Vec<_>>(),
        [8, 24, 0, 16]
    );
    for field in fields {
        let bytes = &code[field.offset..field.offset + 8];
        assert_eq!(bytes, rows[field.row].hole[0].to_le_bytes());
    }
    assert_eq!(placed.into_starts(12), [20, 12]);
}

/// Treating an unboxed int as a tagged double folds every clz32 to 32
/// and drops the input hole entirely. Both integer sources must stay live.
#[cfg(target_arch = "x86_64")]
#[test]
fn clz32_keeps_its_unboxed_integer_operand() {
    use library::{CLZ32, IMM, MEM, MEMINT};
    for source in [MEMINT, IMM] {
        let name = library::name((CLZ32, MEM, source, MEM, true));
        let row = rustc::stencil(&name).expect("integer clz32 row");
        let mut holes: Vec<_> = row.imm32.iter().map(|field| field.index).collect();
        holes.sort_unstable();
        holes.dedup();
        assert_eq!(holes, [0, 1], "{name}");
    }
}
