//! Lane region element tests: comparisons and bounds.

use super::*;

#[test]
fn a_uint8_load_is_an_int32_word_that_no_conversion_touches() {
    use quench_runtime::tier_surface::TypedArrayKind as Kind;
    let crc = "function crc(d) { var c = 0; for (var i = 0; i < 100; i++) { c = (c ^ d[i]) & 255; } return c; }";
    let bytes = region_over(crc, false, false, ElementViews::Typed(Some(Kind::Uint8)));
    assert_eq!(
        conversions(&bytes, &loop_body(&bytes)),
        0,
        "a byte is read as the int32 it is: {bytes}"
    );
}

#[test]
fn matmul_indices_are_computed_in_integer_words_with_no_conversion_in_the_loop() {
    use quench_runtime::tier_surface::TypedArrayKind as Kind;
    let function = entered_region(
        MATMUL,
        ElementViews::Typed(Some(Kind::Float64)),
        IntRange::entering(0),
    );
    let body = loop_body(&function);
    assert_eq!(
        conversions(&function, &body),
        0,
        "an index is no Number that converts to an integer and back: {function}"
    );
    let sums = wide_operations(&function, &body, ir::Opcode::Iadd, |function, operands| {
        operands
            .iter()
            .any(|operand| is_sign_extension(function, *operand))
    });
    assert!(
        sums >= 2,
        "each index adds its int32 to a 64-bit product: {function}"
    );
}

#[test]
fn an_index_that_may_be_a_negative_zero_is_still_an_integer_word() {
    use quench_runtime::tier_surface::TypedArrayKind as Kind;
    // `x * y` is `-0` for a zero and a negative factor, which no integer type holds; an element
    // index reads no sign, so the product is the integer word it would be without that case.
    let source =
        "function f(a, x, y) { var s = 0; for (var i = 0; i < 100; i++) s += a[x * y]; return s; }";
    let function = entered_region(
        source,
        ElementViews::Typed(Some(Kind::Float64)),
        IntRange::FULL,
    );
    let body = loop_body(&function);
    assert_eq!(conversions(&function, &body), 0, "{function}");
    let everything: Vec<ir::Inst> = function
        .layout
        .blocks()
        .flat_map(|block| function.layout.block_insts(block))
        .collect();
    let words = |instructions: &[ir::Inst]| {
        wide_operations(
            &function,
            instructions,
            ir::Opcode::Imul,
            |function, operands| {
                operands
                    .iter()
                    .all(|operand| is_sign_extension(function, *operand))
            },
        )
    };
    assert_eq!(
        words(&everything),
        1,
        "the product runs in 64-bit words: {function}"
    );
    assert_eq!(
        words(&body),
        0,
        "and once, on the loop's entering edge, as its operands are invariant: {function}"
    );
}

#[test]
fn matmul_indices_have_no_int32_overflow_exit_in_the_loop() {
    use quench_runtime::tier_surface::TypedArrayKind as Kind;
    let function = entered_region(
        MATMUL,
        ElementViews::Typed(Some(Kind::Float64)),
        IntRange::entering(0),
    );
    let body = loop_body(&function);
    assert_eq!(
        overflow_exits(&function, &body),
        0,
        "the counter stays below its int32 bound and the indices are words: {function}"
    );
}

#[test]
fn a_counted_loop_compares_its_bound_with_the_array_length_once_and_not_per_access() {
    use quench_runtime::tier_surface::TypedArrayKind as Kind;
    let function = entered_region(
        SUM,
        ElementViews::Typed(Some(Kind::Float64)),
        IntRange::entering(0),
    );
    let body = loop_body(&function);
    let before: Vec<ir::Inst> = function
        .layout
        .blocks()
        .flat_map(|block| function.layout.block_insts(block))
        .filter(|inst| !body.contains(inst))
        .collect();
    assert_eq!(
        bounds_compares(&function, &body),
        0,
        "the loop's accesses carry their proof: {function}"
    );
    assert!(
        version_compares(&function, &before) >= 1,
        "the entry compares the bound with the length: {function}"
    );
    // A loop that writes its bound keeps the per-access test and has nothing to compare at its entry.
    let shrinking = "function sum(a, n) { var s = 0; for (var i = 0; i < n; i++) { s += a[i]; if (s > 1e9) n--; } return s; }";
    let function = entered_region(
        shrinking,
        ElementViews::Typed(Some(Kind::Float64)),
        IntRange::entering(0),
    );
    let body = loop_body(&function);
    assert!(
        bounds_compares(&function, &body) >= 1,
        "a bound the loop writes proves nothing: {function}"
    );
}

#[test]
fn a_masked_index_compares_its_mask_with_the_array_length_once_and_not_per_access() {
    use quench_runtime::tier_surface::TypedArrayKind as Kind;
    // `i & 255` lies in 0..=255 wherever it is read: the entry compares 255 with the length once.
    let masked = "function sum(a, n) { var s = 0; for (var i = 0; i < n; i++) { s += a[i & 255]; } return s; }";
    let function = entered_region(
        masked,
        ElementViews::Typed(Some(Kind::Float64)),
        IntRange::entering(0),
    );
    let body = loop_body(&function);
    let before: Vec<ir::Inst> = function
        .layout
        .blocks()
        .flat_map(|block| function.layout.block_insts(block))
        .filter(|inst| !body.contains(inst))
        .collect();
    assert_eq!(
        bounds_compares(&function, &body),
        0,
        "the masked accesses carry their proof: {function}"
    );
    assert!(
        bounds_compares(&function, &before) >= 1,
        "the entry compares the mask's ceiling with the length: {function}"
    );
    // A loop a previous body left at its header, or whose entries were declined, keeps every access's own test.
    let views = || ElementViews::Typed(Some(Kind::Float64));
    for (left_header, entry_bounds) in [(true, true), (false, false)] {
        let function = region_with_feedback(masked, views(), left_header, entry_bounds);
        let body = loop_body(&function);
        assert!(
            bounds_compares(&function, &body) >= 1,
            "left {left_header}, entry bounds {entry_bounds}: no index is proved: {function}"
        );
    }
}

#[test]
fn a_loop_nest_proves_the_views_of_its_arrays_once_where_their_bases_are_invariant() {
    use quench_runtime::tier_surface::TypedArrayKind as Kind;
    let function = region_over(
        MATMUL,
        false,
        false,
        ElementViews::Typed(Some(Kind::Float64)),
    );
    let kind = Kind::Float64 as u64;
    let everything: Vec<ir::Inst> = function
        .layout
        .blocks()
        .flat_map(|block| function.layout.block_insts(block))
        .collect();
    assert!(
        compares_with(&function, &everything, kind) >= 3,
        "each of `a`, `b` and `c` is proved: {function}"
    );
    assert_eq!(
        compares_with(&function, &loop_body(&function), kind),
        0,
        "no loop of the nest proves a view again per iteration of the one around it: {function}"
    );
}

#[test]
fn an_index_that_adds_an_invariant_base_to_a_counter_compares_base_and_bound_once() {
    use quench_runtime::tier_surface::TypedArrayKind as Kind;
    let source =
        "function row(a, r, n) { var s = 0; for (var k = 0; k < n; k++) s += a[r + k]; return s; }";
    let function = entered_region(
        source,
        ElementViews::Typed(Some(Kind::Float64)),
        IntRange::entering(0),
    );
    let body = loop_body(&function);
    assert_eq!(bounds_compares(&function, &body), 0, "{function}");
}

#[test]
fn matmul_k_loop_multiplies_nothing_and_compares_no_index_with_a_length() {
    use quench_runtime::tier_surface::TypedArrayKind as Kind;
    let function = entered_region(
        MATMUL,
        ElementViews::Typed(Some(Kind::Float64)),
        IntRange::entering(0),
    );
    let body = loop_body(&function);
    let program_product = |function: &ir::Function, operands: [ir::Value; 2]| {
        !operands
            .iter()
            .any(|operand| is_any_constant(function, *operand))
    };
    let products = wide_operations(&function, &body, ir::Opcode::Imul, program_product);
    assert_eq!(
        products, 0,
        "`i * n` is evaluated on the entering edge and `k * n` advances by `n`: {function}"
    );
    assert_eq!(
        bounds_compares(&function, &body),
        0,
        "both accesses carry the entry's proof: {function}"
    );
    let entry = before_loops(&function);
    assert!(
        wide_operations(&function, &entry, ir::Opcode::Imul, program_product) >= 2,
        "the entry holds `i * n` and the start of `k * n`: {function}"
    );
    assert!(
        version_compares(&function, &entry) >= 2,
        "the entry compares the reach of each access with its length: {function}"
    );
}

#[test]
fn a_loop_invariant_product_is_one_word_the_entry_evaluates_once() {
    use quench_runtime::tier_surface::TypedArrayKind as Kind;
    let source = "function f(a, x, y, n) { var s = 0; for (var k = 0; k < n; k++) s += a[x * y + k]; return s; }";
    let function = entered_region(
        source,
        ElementViews::Typed(Some(Kind::Float64)),
        IntRange::entering(0),
    );
    let products = wide_operations(
        &function,
        &loop_body(&function),
        ir::Opcode::Imul,
        |function, operands| {
            !operands
                .iter()
                .any(|operand| is_any_constant(function, *operand))
        },
    );
    assert_eq!(products, 0, "`x * y` does not change with `k`: {function}");
}
